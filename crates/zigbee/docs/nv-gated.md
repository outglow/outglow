Whether this HAL may refuse a write, through [`nv_ready`](Nv::nv_ready) and
[`nv_fits`](Nv::nv_fits).

`false`, the default, is a promise that both are always `true`: the stack
then asks neither and leaves out, when it is compiled, the code that holds
secured frames for a bound of the frame counters it could not store, so a
device on mains (the bulb) carries none of it. A HAL that implements either
method sets it to `true`; the host simulator does, to test the policy.
