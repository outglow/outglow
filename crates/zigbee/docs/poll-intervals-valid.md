Whether the four settings may be taken together: the one check of every
write of Check-inInterval and FastPollTimeout, of Set Long Poll Interval
and Set Short Poll Interval and of a record restored, so that whichever of
them changes, the others still agree with it.

- Check-inInterval is 0 (no check-in, which 3.16.4.2 leaves out of the
  order) or within 0x6E0000, at least Check-inIntervalMin and at least
  LongPollInterval (3.16.4.1.1: a smaller value should be refused);
- LongPollInterval is within 0x04 and 0x6E0000 (Table 3-132), at least
  LongPollIntervalMin and at least ShortPollInterval;
- ShortPollInterval is at least 1 (Table 3-132);
- FastPollTimeout is at least 1 (Table 3-132) and at most
  FastPollTimeoutMax (3.16.4.1.4).

That is Check-in ≥ Long ≥ Short of 3.16.4.2, which says should, kept as a
rule. A LongPollInterval above 7.68 s is valid here, though a parent
need keep a frame for its child only that long (3.16.2): an application
that wants none sets [`PollLimits`] and its default accordingly.
