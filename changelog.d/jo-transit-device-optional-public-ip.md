### Changes

- CLI
  - `doublezero device create --device-type transit` no longer requires `--public-ip`. Without it, the command creates the transit device with the public IP 0.0.0.0. A hybrid or edge device still requires `--public-ip`. `doublezero device update --public-ip 0.0.0.0` removes the public IP of a transit device. Several transit devices can have 0.0.0.0, so the duplicate and dz_prefix checks skip it.
- Serviceability
  - `CreateUser` and `CreateSubscribeUser` refuse a user on a transit device with the new error `UserOnTransitDevice` (custom error 151). A QA or foundation holder cannot bypass this. Before, only `max_users` kept users off a transit device, and a QA payer bypassed it.
  - `UpdateDevice` refuses to change a device that has users to a transit device, with `UserOnTransitDevice`. It reads the stored user count, so an update that also sets `users_count` to 0 is refused too.
- Controller
  - The controller uses the VPNv4 loopback as the BGP router-id of the unicast VRFs when the device has no public IP. Before, it rendered `router-id 0.0.0.0` for such a transit device.
- Client
  - `doublezerod` and `doublezero connect` no longer use the public IP 0.0.0.0 of a transit device as a tunnel endpoint or to match a service to its device.
