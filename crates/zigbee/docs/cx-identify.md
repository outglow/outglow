Starts the identification of endpoint `ep` for `seconds` (0 ends it), as an
Identify command of ZCL8 3.5.2.3.1 would, but without telling the
application: it asked. The end of the time is told as any other,
[`Event::Identify`](crate::stack::Event::Identify) with `seconds` 0.
