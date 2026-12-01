Makes the device poll its parent fast for `ms` from now on behalf of `who`,
as [`Cx::stay_awake`](crate::stack::Cx::stay_awake) does from inside the
application; [`release`](Stack::release) ends that holder's time at once
([`Holder`](crate::stack::Holder)). Without the `sleepy` feature both change
nothing.
