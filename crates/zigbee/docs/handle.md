The transaction of a ZCL command the application sent, as the events about
it name it.

It is the ZCL transaction sequence number of the frame (ZCL8 2.4.1.3), so
that a Default Response (ZCL8 2.5.12.3: the result of the command with the
same number) or another response can be matched to the command;
[`seq`](Handle::seq) reads it. Only the core makes one, in
[`Cx::send`](crate::stack::Cx::send). After 256 sends the numbers come
round again.
