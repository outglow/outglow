The shortest sleep for which the loop of a device of this role asks for
[`Depth::Deep`](crate::hal::Depth::Deep), or `None` when it never does.

A router and an end device with `rx_on_when_idle` keep their receiver on
(R22 3.6.2.2), so they never sleep deep, and neither does a sleepy end
device while it joins ([`run_once`]). A sleepy end device sleeps deep
from 100 ms: on the TLSR8258 deep sleep with retention draws a few µA where
suspend draws 30 to 70 µA, and leaving it costs about 0.4 ms at 3 mA more
than leaving suspend (an example figure of the handbook) (power management reference, sections 6 and 7), which
deep sleep repays after about 25 ms; 100 ms leaves room for the cost of
starting the radio again, which is not measured yet (`PWR-12`).
