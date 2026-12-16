package migrations

import (
	"context"
	"crypto/tls"
	"database/sql"
	"fmt"
	"log/slog"

	"github.com/ClickHouse/clickhouse-go/v2"
	"github.com/pressly/goose/v3"
)

// VersionTable is the goose version table of this migration set. The migration set in
// telemetry/migrations, which gnmi-writer and flow-enricher apply, uses the goose default table in
// the same database. If the two sets share one table, each set reads the versions of the other
// set and goose stops on the versions that it does not have.
const VersionTable = "goose_db_version_internet_latency_collector"

// RunMigrations applies the pending migrations of this set against ClickHouse.
func RunMigrations(addr, database, username, password string, secure bool, log *slog.Logger) error {
	opts := &clickhouse.Options{
		Addr: []string{addr},
		Auth: clickhouse.Auth{
			Database: database,
			Username: username,
			Password: password,
		},
	}
	if secure {
		opts.TLS = &tls.Config{}
	}
	db := clickhouse.OpenDB(opts)
	defer func() { _ = db.Close() }()

	if err := db.Ping(); err != nil {
		return fmt.Errorf("migration ping: %w", err)
	}

	return Up(context.Background(), db, log)
}

// Up applies the pending migrations of this set on an open connection.
func Up(ctx context.Context, db *sql.DB, log *slog.Logger) error {
	provider, err := goose.NewProvider(goose.DialectClickHouse, db, FS,
		goose.WithTableName(VersionTable),
		goose.WithSlog(log),
	)
	if err != nil {
		return fmt.Errorf("goose provider: %w", err)
	}
	if _, err := provider.Up(ctx); err != nil {
		return fmt.Errorf("goose up: %w", err)
	}
	return nil
}
