The commands of the client (ZCL8 3.16.5.2), for the application's
[`command`](crate::stack::Application::command); returns what that does,
`None` for a payload too short (MALFORMED_COMMAND).

- **Check-in Response** (0x00: Start Fast Polling, bool; Fast Poll Timeout,
  uint16; 3.16.5.3). FAILURE from a node that has no binding of the cluster
  (3.16.5.3, should; shall be other than SUCCESS) and outside the wait after
  a check-in, which ends at 7.68 s or when every node checked in with has
  answered (after the temporary fast poll mode, the same). INVALID_FIELD
  for a timeout above FastPollTimeoutMax (3.16.5.3.1.2: shall be other than
  SUCCESS, INVALID_FIELD suggested) and for a boolean other than 0 or 1.
  Otherwise SUCCESS: with Start true the node asks for fast polling for the
  timeout, or for FastPollTimeout when it is 0, which it leaves as it is
  (3.16.5.3.1.2); with Start false for none, and its timeout is ignored
  (may). The device polls fast until the longest request ends (3.16.6.2,
  shall), and stops at once when every node answered and none asked.
- **Fast Poll Stop** (0x01, 3.16.5.4). FAILURE from a node without a
  binding (should; shall be other than SUCCESS) and from one that has no
  fast polling running (should). Otherwise its request ends; SUCCESS when
  no other request runs and the fast polling stops, FAILURE when another
  node's request keeps it going (should).
- **Set Long Poll Interval** (0x02, uint32, 3.16.5.5) and **Set Short Poll
  Interval** (0x03, uint16, 3.16.5.6): a value that is not
  [`valid`](Intervals::valid) with the others is refused with INVALID_VALUE
  and changes nothing (shall); one that is becomes the attribute (shall)
  and the core's [`PollRate`](crate::stack::PollRate) at once.

A frame of the server side or a manufacturer-specific one, and any other
command, is UNSUP_COMMAND. The application stores the
[`record`](PollControl::record) when it differs after the command.
