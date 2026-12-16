package metrics

import (
	"github.com/prometheus/client_golang/prometheus"
	"github.com/prometheus/client_golang/prometheus/promauto"
)

const (
	ErrorTypeSubmissionRetriesExhausted = "submission_retries_exhausted"
	ErrorTypeGetCurrentEpoch            = "get_current_epoch"
)

var (
	// Build information metric
	BuildInfo = promauto.NewGaugeVec(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_build_info",
		Help: "Build information of the internet latency collector",
	}, []string{"version", "commit", "date"})

	// Blockchain exchange fetch metrics
	DoublezeroExchangeFetchTotal = promauto.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_exchange_fetch_total",
		Help: "Total number of attempts to fetch doublezero exchanges from blockchain",
	}, []string{"status"})

	DoublezeroExchanges = promauto.NewGauge(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_exchanges",
		Help: "Number of doublezero exchanges fetched from blockchain",
	})

	// Common metrics for both collectors
	CollectionRunsTotal = promauto.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_collection_runs_total",
		Help: "Total number of successful collection runs",
	}, []string{"data_provider"})

	CollectionFailuresTotal = promauto.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_collection_failures_total",
		Help: "Total number of failed collection runs",
	}, []string{"data_provider"})

	ExporterErrorsTotal = promauto.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_exporter_errors_total",
		Help: "Total number of errors from the exporter",
	}, []string{"error_type", "circuit"})

	ExporterExchangeNotFoundTotal = promauto.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_exporter_exchange_not_found_total",
		Help: "Total number of exchange not found warnings from the exporter",
	}, []string{"exchange"})

	ExporterPartitionedBufferSize = promauto.NewGaugeVec(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_exporter_partitioned_buffer_size",
		Help: "Number of partitioned buffers from the exporter",
	}, []string{"data_provider", "source_exchange_pk", "target_exchange_pk"})

	ExporterSubmitterAccountFull = promauto.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_exporter_submitter_account_full",
		Help: "Number of times the exporter has encountered a submitter account full error",
	}, []string{"data_provider", "source_exchange_pk", "target_exchange_pk", "epoch"})

	ExporterClickHouseRecordsWrittenTotal = promauto.NewCounter(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_exporter_clickhouse_records_written_total",
		Help: "Total number of records written to ClickHouse by the exporter",
	})

	ExporterClickHouseInsertErrorsTotal = promauto.NewCounter(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_exporter_clickhouse_insert_errors_total",
		Help: "Total number of record batches the exporter failed to write to ClickHouse, because a record failed validation or the insert failed",
	})

	LatencySamplesPerCollectionIntervalExpected = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_latency_samples_per_collection_interval_expected",
		Help: "Expected number of exchange pair latency samples per collection interval",
	}, []string{"data_provider", "circuit"})

	LatencySamplesPerCollectionIntervalActual = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_latency_samples_per_collection_interval_actual",
		Help: "Actual number of exchange pair latency samples exported per collection interval",
	}, []string{"data_provider", "circuit"})

	LatencySamplesPerCollectionIntervalMissing = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_latency_samples_per_collection_interval_missing",
		Help: "Number of exchange pair latency samples that were expected but not received per collection interval",
	}, []string{"env", "circuit", "data_provider"})

	DistanceFromExchangeToProbe = promauto.NewGaugeVec(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_distance_from_exchange_to_probe_km",
		Help: "Haversine distance in kilometers from exchange to its nearest probe",
	}, []string{"provider", "exchange_code"})

	// RIPE Atlas specific metrics
	RipeatlasMeasurementManagementRunsTotal = promauto.NewCounter(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_measurement_management_runs_total",
		Help: "Total number of successful ripeatlas measurement management runs",
	})

	RipeatlasMeasurementManagementFailuresTotal = promauto.NewCounter(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_measurement_management_failures_total",
		Help: "Total number of failed ripeatlas measurement management runs",
	})

	RipeatlasCreditBalance = promauto.NewGauge(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_credit_balance",
		Help: "Current RIPE Atlas credit balance",
	})

	RipeatlasTotalMeasurements = promauto.NewGauge(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_total_measurements",
		Help: "Total number of RIPE Atlas measurements being tracked",
	})

	RipeatlasProbesPerMeasurement = promauto.NewGauge(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_probes_per_location",
		Help: "Number of source probes per location (exchanges minus 1)",
	})

	// RipeatlasSourcesWithoutSamples counts source probes that have produced no
	// successful sample since their measurement was created. Each one silently darks the
	// circuit it serves, since a circuit is enlisted exactly once. It does not say why:
	// an enlistment RIPE never dispatched and a path at total packet loss both land here.
	RipeatlasSourcesWithoutSamples = promauto.NewGaugeVec(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_sources_without_samples",
		Help: "Source probes with no successful sample since their measurement was created, past the grace period, by source location",
	}, []string{"source_location"})

	// RipeatlasCloudRecordsDroppedTotal counts cloud mode results that the export skips, by
	// reason. The export moves past a skipped result, so this counter is the only trace of it.
	RipeatlasCloudRecordsDroppedTotal = promauto.NewCounterVec(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_cloud_records_dropped_total",
		Help: "Total number of RIPE Atlas results that cloud mode did not export, by reason",
	}, []string{"reason"})

	RipeatlasExpectedDailyCredits = promauto.NewGauge(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_expected_daily_credits",
		Help: "Estimated daily RIPE Atlas credit usage (rough estimate, actual may vary)",
	})

	RipeatlasExpectedDailyResults = promauto.NewGauge(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_ripeatlas_expected_daily_results",
		Help: "Expected daily RIPE Atlas results (constrained by 100k daily limit)",
	})

	RunDurationSeconds = promauto.NewHistogramVec(prometheus.HistogramOpts{
		Name:    "doublezero_internet_latency_collector_run_duration_seconds",
		Help:    "Duration of collector tasks in seconds",
		Buckets: []float64{1, 5, 10, 30, 60, 120, 180, 300, 600},
	}, []string{"data_provider", "task"})

	// Wheresitup specific metrics
	WheresitupJobCreationRunsTotal = promauto.NewCounter(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_wheresitup_job_creation_runs_total",
		Help: "Total number of successful wheresitup job creation runs",
	})

	WheresitupJobCreationFailuresTotal = promauto.NewCounter(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_wheresitup_job_creation_failures_total",
		Help: "Total number of failed wheresitup job creation runs",
	})

	WheresitupCreditBalance = promauto.NewGauge(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_wheresitup_credit_balance",
		Help: "Current Wheresitup credit balance",
	})

	WheresitupPendingJobs = promauto.NewGauge(prometheus.GaugeOpts{
		Name: "doublezero_internet_latency_collector_wheresitup_pending_jobs",
		Help: "Number of wheresitup jobs still pending (not yet completed or failed)",
	})

	// WheresitupExpiredJobsTotal counts jobs dropped from tracking with their results already
	// discarded, each one a sample paid for and never collected. WheresitupPendingJobs cannot
	// show this: a dropped job leaves that gauge, so a total stall reads as a falling count.
	WheresitupExpiredJobsTotal = promauto.NewCounter(prometheus.CounterOpts{
		Name: "doublezero_internet_latency_collector_wheresitup_expired_jobs_total",
		Help: "Total number of wheresitup jobs dropped from tracking with their results already discarded by the API",
	})

	WheresitupAPIResponseDuration = promauto.NewHistogram(prometheus.HistogramOpts{
		Name:    "doublezero_internet_latency_collector_wheresitup_api_response_duration_seconds",
		Help:    "Duration of wheresitup GetJobResults API calls in seconds",
		Buckets: []float64{0.1, 0.25, 0.5, 1, 2, 5, 10, 30},
	})
)

// WheresitupMetrics lists the metrics that only the WheresItUp collector sets.
var WheresitupMetrics = []prometheus.Collector{
	WheresitupJobCreationRunsTotal,
	WheresitupJobCreationFailuresTotal,
	WheresitupCreditBalance,
	WheresitupPendingJobs,
	WheresitupExpiredJobsTotal,
	WheresitupAPIResponseDuration,
}

// UnregisterWheresitup removes the WheresItUp metrics from the default registry. Cloud mode runs
// no WheresItUp collector, so these metrics would stay at zero, and an alert on the credit balance
// would fire.
func UnregisterWheresitup() {
	for _, collector := range WheresitupMetrics {
		prometheus.Unregister(collector)
	}
}

func init() {
	// Register the metrics that we don't want to auto-initialize with zero values
	prometheus.MustRegister(LatencySamplesPerCollectionIntervalExpected)
	prometheus.MustRegister(LatencySamplesPerCollectionIntervalActual)
	prometheus.MustRegister(LatencySamplesPerCollectionIntervalMissing)
}
