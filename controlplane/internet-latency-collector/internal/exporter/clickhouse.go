package exporter

import (
	"context"
	"crypto/tls"
	"errors"
	"fmt"
	"log/slog"
	"strings"
	"time"

	"github.com/ClickHouse/clickhouse-go/v2"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/metrics"
)

const DefaultClickHouseTable = "cloud_region_latency"

// clickHouseColumns lists the target table's columns in the order values are appended.
var clickHouseColumns = []string{
	"event_ts",
	"ingested_at",
	"origin_cloud",
	"origin_region",
	"target_cloud",
	"target_region",
	"data_provider",
	"probe_id",
	"rtt_us",
	"packets_sent",
	"packets_received",
}

type ClickHouseBatchInserter interface {
	Insert(ctx context.Context, records []Record) error
	Close() error
}

type ClickHouseExporterConfig struct {
	Logger      *slog.Logger
	Addr        string
	Database    string
	Username    string
	Password    string
	TLSDisabled bool
	Table       string

	// Inserter replaces the ClickHouse connection. When nil, a connection is opened from Addr,
	// Database, Username and Password.
	Inserter ClickHouseBatchInserter
}

func (c *ClickHouseExporterConfig) Validate() error {
	if c.Logger == nil {
		return errors.New("logger is required")
	}
	if c.Inserter == nil && c.Addr == "" {
		return errors.New("clickhouse address is required")
	}
	if c.Inserter == nil && c.Database == "" {
		return errors.New("clickhouse database is required")
	}
	return nil
}

// ClickHouseExporter writes each call of WriteRecords to ClickHouse before it returns. It keeps no
// buffer: the caller advances its read position only after a write succeeds, so after a failed
// write the caller reads the same results again and RIPE Atlas holds them until then.
type ClickHouseExporter struct {
	log      *slog.Logger
	inserter ClickHouseBatchInserter
	table    string
}

func NewClickHouseExporter(cfg ClickHouseExporterConfig) (*ClickHouseExporter, error) {
	if err := cfg.Validate(); err != nil {
		return nil, fmt.Errorf("failed to validate clickhouse exporter config: %w", err)
	}

	table := cfg.Table
	if table == "" {
		table = DefaultClickHouseTable
	}

	inserter := cfg.Inserter
	if inserter == nil {
		chOpts := &clickhouse.Options{
			Addr: []string{cfg.Addr},
			Auth: clickhouse.Auth{
				Database: cfg.Database,
				Username: cfg.Username,
				Password: cfg.Password,
			},
		}
		if !cfg.TLSDisabled {
			chOpts.TLS = &tls.Config{}
		}

		conn, err := clickhouse.Open(chOpts)
		if err != nil {
			return nil, fmt.Errorf("failed to open clickhouse connection: %w", err)
		}
		// Open does not dial, so ping to settle the address, credentials and database here. A
		// bad setting then fails at startup instead of on every write.
		if err := conn.Ping(context.Background()); err != nil {
			return nil, fmt.Errorf("clickhouse ping: %w", err)
		}
		inserter = &clickHouseConnInserter{
			conn:     conn,
			database: cfg.Database,
			table:    table,
		}
	}

	cfg.Logger.Info("Created ClickHouse exporter", slog.String("table", table))

	return &ClickHouseExporter{
		log:      cfg.Logger,
		inserter: inserter,
		table:    table,
	}, nil
}

// WriteRecords inserts the records as one batch. It returns an error when a record fails
// validation or the insert fails, and it keeps none of the records, so the caller must not advance
// past them. Both failures count on ExporterClickHouseInsertErrorsTotal, because a write that a bad
// record stops every cycle stalls the feed the same way as a failed insert.
func (e *ClickHouseExporter) WriteRecords(ctx context.Context, records []Record) error {
	if len(records) == 0 {
		return nil
	}

	for _, record := range records {
		if err := record.Validate(); err != nil {
			metrics.ExporterClickHouseInsertErrorsTotal.Inc()
			return fmt.Errorf("invalid record: %w", err)
		}
		if err := record.Cloud.Validate(); err != nil {
			metrics.ExporterClickHouseInsertErrorsTotal.Inc()
			return fmt.Errorf("invalid record: %w", err)
		}
	}

	if err := e.inserter.Insert(ctx, records); err != nil {
		metrics.ExporterClickHouseInsertErrorsTotal.Inc()
		return fmt.Errorf("failed to insert %d records into %s: %w", len(records), e.table, err)
	}

	metrics.ExporterClickHouseRecordsWrittenTotal.Add(float64(len(records)))
	e.log.Debug("Wrote records to ClickHouse",
		slog.String("table", e.table),
		slog.Int("records", len(records)))
	return nil
}

func (e *ClickHouseExporter) Close() error {
	return e.inserter.Close()
}

type clickHouseConnInserter struct {
	conn     clickhouse.Conn
	database string
	table    string
}

func (i *clickHouseConnInserter) Insert(ctx context.Context, records []Record) error {
	query := fmt.Sprintf("INSERT INTO %s.%s (%s)", i.database, i.table, strings.Join(clickHouseColumns, ", "))

	batch, err := i.conn.PrepareBatch(ctx, query)
	if err != nil {
		return fmt.Errorf("failed to prepare batch: %w", err)
	}

	ingestedAt := time.Now().UTC()
	for n, record := range records {
		err := batch.Append(
			record.Timestamp.UTC(),
			ingestedAt,
			record.Cloud.SourceCloud,
			record.SourceExchangeCode,
			record.Cloud.TargetCloud,
			record.TargetExchangeCode,
			string(record.DataProvider),
			record.Cloud.ProbeID,
			uint32(record.RTT.Microseconds()),
			record.Cloud.PacketsSent,
			record.Cloud.PacketsReceived,
		)
		if err != nil {
			_ = batch.Abort()
			return fmt.Errorf("failed to append record %d to batch: %w", n, err)
		}
	}

	if err := batch.Send(); err != nil {
		return fmt.Errorf("failed to send batch: %w", err)
	}
	return nil
}

func (i *clickHouseConnInserter) Close() error {
	return i.conn.Close()
}
