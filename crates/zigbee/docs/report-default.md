A report the device makes without being asked: one of the reporting
configurations an application lists in
[`Application::default_reports`], in force from the start, as BDB 3.0.1
(6.7) asks for the attributes a device type must report.

- `at`: the attribute. `at.mfr` says only whether it is
  manufacturer-specific; the report is read and sent under
  [`Identity::manufacturer_code`](crate::stack::Identity::manufacturer_code),
  as every manufacturer-specific report.
- `min_s`, `max_s`: the minimum and maximum reporting intervals in seconds,
  as in Configure Reporting. `max_s` of 0 sends no periodic report, 0xFFFF
  none at all.
- `change`: the reportable change, in the encoding of the attribute's type
  (the bits of a `single`); 0 for a type that is not analog. A report of a
  change is sent when the value has moved by at least this much (by at
  least one for 0) and `min_s` has passed since the last report.

Configure Reporting changes a default report like any other, and a
configuration with the minimum interval 0xFFFF and the maximum 0 puts it
back to these values; a maximum of 0xFFFF switches it off, and it stays
off across restarts until it is configured again.
