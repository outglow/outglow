The transaction of a ZCL command the application sent, as the events about
it name it.

It is the ZCL transaction sequence number of the frame (ZCL8 2.4.1.3), so
that a Default Response (ZCL8 2.5.12.3: the result of the command with the
same number) or another response can be matched to the command;
[`seq`](Handle::seq) reads it. Only the core makes one. On this branch no
frame of the application's is sent yet, so no handle exists: the sending
(`Cx::send`) comes with the ticket of client commands (ZCL-04), the
matching of the answers with the one of client responses (ZCL-05).
