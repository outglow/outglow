The settings to keep across a restart (ZCL-08 step 7: in the application's
NV), [`RECORD_LEN`](RECORD_LEN) octets: a version, then Check-inInterval,
LongPollInterval, ShortPollInterval and FastPollTimeout, little-endian. The
time of the next check-in and the fast polling are not in it.
