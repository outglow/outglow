The Basic cluster (0x0000, ZCL8 3.2) for any application: its attributes
from one [`BasicInfo`](crate::stack::basic::BasicInfo), and the core's part of Reset to Factory Defaults.

Every device needs a Basic server, and its values are the node's (the same
names and versions that OTA and touchlink use), so it is the core's to
write, not each application's. The application still lists the cluster in
the input clusters of its endpoints and serves it, by handing it to this
module:

```text
fn attributes(.., cluster, .., each) { if cluster == basic::CLUSTER { basic::attributes(each) } .. }
fn read(&mut self, cx, at, out)      { if at.cluster == basic::CLUSTER { basic::read(&self.basic(cx.node()).unwrap(), at.id, out); } .. }
fn basic(&self, node)                { Some(BasicInfo { power_source: PowerSource::Battery, ..BasicInfo::new(node) }) }
```

so that an application with several endpoints that are not alike (ZCL
allows a Basic per endpoint) can still answer one of them itself.
[`Application::basic`](crate::stack::Application::basic) is the one place
the values come from: the attributes read through it, and the core asks it
for the power source ([`Stack::basic`](crate::stack::Stack::basic)), which
the Node Power Descriptor of ZDO is to be built from (R22 2.3.2.4; the ZDO
answer is still the fixed mains one, the end device's tickets change it).

# Attributes

[`ATTRIBUTES`](crate::stack::basic::ATTRIBUTES) lists them, in ascending order, all read-only and none
reportable; [`attributes`](crate::stack::basic::attributes) hands them to the core's `each`, [`read`](crate::stack::basic::read)
encodes a value.

| Id | Attribute | Type | Value |
|---|---|---|---|
| 0x0000 | ZCLVersion | uint8 | [`ZCL_VERSION`](crate::stack::basic::ZCL_VERSION), 8 (shall be 8 for this revision, 3.2.2.2.1) |
| 0x0001 | ApplicationVersion | uint8 | [`BasicInfo::app_version`](crate::stack::basic::BasicInfo::app_version) |
| 0x0002 | StackVersion | uint8 | [`STACK_VERSION`](crate::stack::basic::STACK_VERSION), 2 |
| 0x0003 | HWVersion | uint8 | [`BasicInfo::hw_version`](crate::stack::basic::BasicInfo::hw_version) |
| 0x0004 | ManufacturerName | string | [`BasicInfo::manufacturer`](crate::stack::basic::BasicInfo::manufacturer) |
| 0x0005 | ModelIdentifier | string | [`BasicInfo::model`](crate::stack::basic::BasicInfo::model) |
| 0x0006 | DateCode | string | [`BasicInfo::date_code`](crate::stack::basic::BasicInfo::date_code) |
| 0x0007 | PowerSource | enum8 | [`BasicInfo::power_source_value`](crate::stack::basic::BasicInfo::power_source_value) |
| 0x0008 | GenericDeviceClass | enum8 | [`BasicInfo::device_class`](crate::stack::basic::BasicInfo::device_class) |
| 0x0009 | GenericDeviceType | enum8 | [`BasicInfo::device_type`](crate::stack::basic::BasicInfo::device_type) |
| 0x000A | ProductCode | octstr | empty |
| 0x000B | ProductURL | string | empty |
| 0x0012 | DeviceEnabled | bool | 1, read-only (ZCL8 makes it writable; the lamp has always had it read-only) |
| 0x4000 | SWBuildID | string | [`BasicInfo::sw_build`](crate::stack::basic::BasicInfo::sw_build) |
| 0xFFFD | ClusterRevision | uint16 | [`REVISION`](crate::stack::basic::REVISION), 3 (the highest of 3.2.1.1) |

ZCLVersion and PowerSource are the only mandatory ones (Table 3-7); the
others are the set the lamp has always shown, so that a node keeps
answering Discover Attributes as before.

# Reset to Factory Defaults

The command 0x00 ([`RESET_TO_FACTORY_DEFAULTS`](crate::stack::basic::RESET_TO_FACTORY_DEFAULTS)) resets every attribute of
every cluster to its default and leaves the network, bindings, groups and
other persistent data alone (3.2.2.3.1). On an endpoint whose input clusters
list Basic the core takes it without a manufacturer code, client to server,
and does its own part first: the
[default reports](crate::stack::Application::default_reports) go back to
their configuration and the `Tables` record is stored. Then it calls
[`Application::reset_to_defaults`](crate::stack::Application::reset_to_defaults),
once, and, with the `sense` feature, resets the motion sensing settings.
It answers `SUCCESS` by the usual rules; the application may hold the
answer with [`Cx::hold_reply`](crate::stack::Cx::hold_reply). The
application's [`command`](crate::stack::Application::command) does not see
the command. This is not [`Application::factory_reset`](crate::stack::Application::factory_reset),
which is leaving the network.
