The node of the ZCL frame the core is handling, `None` outside one: inside
`read`, `check`, `write`, `command` and the `event` of a response it is the
[`Peer`] the frame came from. Always `None` without the feature
`sender-check`.
