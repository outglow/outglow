How the OTA client paces a download (ZCL8 11.13.6.2.8, 11.13.8.4, 11.15.3).

| Field | Meaning |
|---|---|
| `block` | the largest block asked for, the Maximum Data Size of each Image Block Request; 48 octets fit one frame without fragmentation |
| `block_gap_ms` | the least time from one Image Block Request to the next, counted from the request; the server's MinimumBlockPeriod, when longer, is taken instead (11.13.6.2.8: never faster, may be slower) |
| `burst_blocks` | after that many blocks the client rests; 0 is no limit |
| `burst_rest_ms` | the rest after a burst, without any request; a rest of 10 s or more stores the place in the file first, so that a battery change in it costs nothing already downloaded |
| `response_wait_ms` | the wait for the answer to an Image Block Request before it is sent again |
| `retries` | how often one block is asked for again before the download is given up |
| `query_period_ms` | the time from the end of one query, download or failure to the next Query Next Image Request, with or without an Image Notify (11.8.1) |
| `checkpoint` | every that many octets of the image the place in the file and the state of the parser go to NV (`NvItem::OtaProgress`), within the NV policy of PWR-08 |
| `block_period` | the client has the attribute MinimumBlockPeriod (0x0009): each Image Block Request has field control 0x02 and the attribute's value (11.13.6.2.8), and the attribute is read as any other |

[`MAINS`](OtaPolicy::MAINS) is the lamp's download as it always was:
blocks of 48 octets one after the other, each asked for again after 2.5 s
up to eight times, a query a day, a checkpoint every 4 KB, and no
MinimumBlockPeriod field in its requests (the attribute is optional, Table
11-10). [`SLEEPY`](OtaPolicy::SLEEPY) is the same with the field and the
attribute. A sleeping end device polls its parent fast only from each
request to its answer (11.8.2, "should poll faster while downloading";
the core's wait for an answer, ED-08), and sleeps until the next request is
due: the time to the next block is a deadline of
[`Stack::next_deadline`](crate::stack::Stack::next_deadline).

A WAIT_FOR_DATA answer is waited for at least to its RequestTime
(11.13.8.2.8); its MinimumBlockPeriod field, when present, is the
attribute's new value for the rest of the download, and its absence means
0 (11.13.8.2.9). Equal times and no period allow the next request at once
(11.13.8.4).
