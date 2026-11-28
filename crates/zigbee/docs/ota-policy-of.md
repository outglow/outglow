The policy a node of `role` downloads with unless
[`Stack::set_ota_policy`](crate::stack::Stack::set_ota_policy) chose
another: [`MAINS`](OtaPolicy::MAINS) for a node that listens,
[`SLEEPY`](OtaPolicy::SLEEPY) for a sleeping end device.
