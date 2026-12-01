How long a sleepy end device stays awake and polls fast after it joined or
rejoined, 180 s: the window in which a coordinator interviews it, binds it
and configures its reports. It is `bdbcMinCommissioningTime` (BDB 3.0.1
5.1.2), the time a network stays open for joining. While the window is
open, each ZDO request it answers extends it by 15 s, to at most 10 minutes
after it opened. It holds the node awake as
[`Holder::Commissioning`](crate::stack::Holder).
