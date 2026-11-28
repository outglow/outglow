The phase of the OTA client, from [`Core::ota_state`](crate::stack::Core::ota_state).

| State | Meaning |
|---|---|
| `Idle` | nothing in progress; the next query is due 30 s after start, then the query period of the [`OtaPolicy`](crate::stack::OtaPolicy) after the last (a day by default), an hour after the application refused to go on with a download |
| `Querying` | looking for a server, or waiting for its answer to "is there a newer image" |
| `Downloading` | requesting blocks, at the pace of the [`OtaPolicy`](crate::stack::OtaPolicy) and of the server's MinimumBlockPeriod, or resting between bursts, or waiting for the flash to be writable again |
| `Finishing` | the image is complete and good; Upgrade End was sent and the server's answer is awaited. With no answer after three repeats, 20 s apart, the image is activated |
| `Waiting` | waiting for the activation time the server gave |
| `Held` | the server said to wait for its word, or named a time more than 20 days away; the client sends Upgrade End again after an hour, or after 20 days |

Built without the feature `ota-client` the stack has no OTA client and the
state is always `Idle`.

The firmware of this repository uses the state to decide who may use the
flash area a downloaded image is staged in: it releases the area while the
state is `Idle` or `Querying`.
