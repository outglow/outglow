Whether the OTA client may download now
([`OtaStage`](crate::stack::OtaStage)): a battery device refuses when its
battery is low (ZCL-07), before the flash is erased or written. Refused at
`Start`, the client goes back to its query period; refused at `Continue`,
it stores its place in the file (`NvItem::OtaProgress`), sends no Upgrade
End Request and asks the server again an hour later, and the download goes
on from that place if the server still offers the same file. `true` by
default.
