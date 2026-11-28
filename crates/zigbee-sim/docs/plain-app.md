The smallest application with something to switch: an On/Off Output
(device 0x0002 of the Home Automation profile) on endpoint 1, with Basic and
Identify (which the stack serves itself), the On/Off cluster's attribute OnOff
and its commands Off, On and Toggle (ZCL8 3.8.2), the Diagnostics cluster
where the stack serves it, and the OTA client cluster
where the stack has it. It has no default reports. Every command for it is
recorded in `commands` (cluster, command, payload), so a test can see what
reached the application; any other command is answered UNSUP_COMMAND.
