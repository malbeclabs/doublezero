### Changes

- Client
  - `doublezerod` turns off GRO on each tunnel device that it creates or finds, on every connect. Tunnel traffic gains nothing from GRO.
  - `doublezerod` drops GRE packets that arrive through a tunnel device, with a `clsact` qdisc and two `flower` ingress filters. GRE-in-GRE is never valid DoubleZero traffic, so a GRE tunnel that a user runs inside a DoubleZero tunnel no longer receives packets.
  - When `doublezerod` cannot apply either setting, it logs a warning that names the tunnel and brings the tunnel up as before.
