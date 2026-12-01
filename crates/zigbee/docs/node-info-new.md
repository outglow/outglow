A `NodeInfo` with the names and the role and nothing of a product: no
software build string, versions, manufacturer code, OTA image type and file
version 0, no touchlink master key, no install code, and mains powered
exactly when the role routes. A device that is not the lamp fills in the
rest it has with the struct update syntax, in a `const`:

```text
pub const NODE: NodeInfo = NodeInfo { manufacturer_code: 0x1141, image_type: 0x0400, ..NodeInfo::new("Outglow", "example-plug", Role::Router) };
```

An end device on mains (`Role::EndDevice { rx_on_when_idle: true }` behind a
wall socket) sets `mains_powered` itself; the default follows the role
because a router keeps its receiver on and is in practice on mains, and an
end device usually is not. The manufacturer code 0 is a placeholder: a
product that shows manufacturer-specific attributes or takes OTA images
sets its own.
