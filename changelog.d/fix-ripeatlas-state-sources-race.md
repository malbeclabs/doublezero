### Changes

- Collector
  - The RIPE Atlas collector copies the source probe list when it reads measurement metadata. The
    export pass wrote to the same memory that the management pass read without a lock.
