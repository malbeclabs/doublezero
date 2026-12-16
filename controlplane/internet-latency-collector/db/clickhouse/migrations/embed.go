// Package migrations holds the ClickHouse migrations that the internet latency collector owns.
package migrations

import "embed"

//go:embed [0-9]*.sql
var FS embed.FS
