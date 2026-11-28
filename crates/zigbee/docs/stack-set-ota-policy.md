Chooses the [`OtaPolicy`](crate::stack::OtaPolicy) of the OTA client
instead of [`OtaPolicy::of`](crate::stack::OtaPolicy::of) its role. Kept
by a node with the feature `sleepy` until the next construction (a deep
sleep that loses the memory of the stack forgets it, so the product sets it
again at each start); without the feature, the policy is the role's and
this changes nothing, so the lamp takes no octet for it.
