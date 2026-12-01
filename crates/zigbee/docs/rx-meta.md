What the HAL knows about a received frame, returned by [`Radio::receive`].

| Field | Meaning |
|---|---|
| `len` | length of the MPDU in the buffer, without the FCS |
| `lqi` | link quality, 0 (worst) to 255 (best) |
| `rssi` | signal strength in dBm |
| `end_us` | when the frame ended, in microseconds of a free-running wrapping counter; the time base of [`TimedRadio::transmit_at`] |

The scale the stack expects of `lqi` is given in the Radio section of the
documentation of [this module](self).
