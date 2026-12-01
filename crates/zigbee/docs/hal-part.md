How the stack reaches a part of the HAL that a device may not have: one
trait per part, implemented by [`Present`](crate::hal::Present) for a HAL that implements the
part's trait and by [`Absent`](crate::hal::Absent) for any HAL. No other type implements them.

Where a part is absent:

| Part | A call that hands something over | A call that asks |
|---|---|---|
| [`ParentRadio`](crate::hal::ParentRadio) | no list of pending frames or children is kept; nothing sets the frame-pending bit of an ACK | |
| [`TimedRadio`](crate::hal::TimedRadio) | the frame is not sent (a Green Power answer is lost) | |
| [`NoiseRadio`](crate::hal::NoiseRadio) | | no noise floor (`None`), and the radio is never asked: `measures_noise` is `false`, so there is no deadline for it |
| [`SleepyRadio`](crate::hal::SleepyRadio) | the receiver stays on | |
| [`ExtraPanRadio`](crate::hal::ExtraPanRadio) | no other PAN's broadcasts pass the filter | |
| [`OtaStorage`](crate::hal::OtaStorage) | nothing is written or activated | no room for an image: `ota_begin` and `ota_resume` are `false`, so a download is refused, and `ota_busy` is `false` (nothing else holds it) |
| [`Retain`](crate::hal::Retain) | nothing is kept over a reset or a deep sleep | nothing retained or hibernated (`None`) and no period for a copy |
| [`BlackBoxStore`](crate::hal::BlackBoxStore) | | no box (`None`): the recorder is off |
| [`ZclObserver`](crate::hal::ZclObserver) | nothing observes the frames | |

These are the answers of a device without the part, not stand-ins for one
that has it: a HAL that has a part and cannot use it at a moment (no room
for this image, no noise measurement now) implements the trait and says so
there.
