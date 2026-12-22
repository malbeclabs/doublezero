### Changes

- Controller
  - The device config turns on the hardware counters for sub-interfaces, in and out. Without them, EOS does not export counters for a link on a sub-interface (such as `Port-Channel1000.2014`), and the link has no traffic data.
