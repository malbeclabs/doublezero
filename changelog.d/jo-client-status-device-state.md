### Changes

- CLI
  - `doublezero status` shows the onchain status of the current device in a new `Device Status` column, and `--json` adds `current_device_status`, a string such as `"activated"` or `"drained"`. When the device is not activated, for example drained for maintenance, the table output ends with a warning. `doublezerod` sends the status in `/v2/status`. With an older daemon, the column shows `N/A`. (#2590)
