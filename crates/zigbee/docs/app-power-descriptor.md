The node's power descriptor, asked at every Power_Desc_req (Zigbee R22
2.3.2.4, the descriptor is dynamic). The default is
[`PowerDescriptor::of`](crate::stack::PowerDescriptor::of) the node: mains
powered `0xC110`, or a disposable battery at full level. A battery device
gives its kind of battery and its last measured level, for example
`PowerDescriptor::battery(PowerDescriptor::RECHARGEABLE, battery.percentage_x2())`
with the [`power_config`](crate::stack::power_config) cluster's
[`Battery`](crate::stack::power_config::Battery).
