What [`Application::attributes`] says about one attribute.

- `ty`: the ZCL data type identifier. Write Attributes must name exactly
  this type. The foundation knows the lengths of data8 to data32
  (0x08–0x0B), boolean (0x10), bitmap8 to bitmap32 (0x18–0x1B), uint8 to
  uint32 (0x20–0x23), int8 to int32 (0x28–0x2B), enum8 and enum16
  (0x30, 0x31), single (0x39), octet string (0x41) and character string
  (0x42); a write of any other type is refused with
  `INVALID_DATA_TYPE`. Reads of other types work: the core copies what
  [`Application::read`] appends.
- `writable`: Write Attributes may change it; otherwise the core answers
  `READ_ONLY` and never calls [`Application::check`] or
  [`Application::write`] for it.
- `reportable`: Configure Reporting may configure a report of it;
  otherwise the core answers `UNREPORTABLE_ATTRIBUTE` (except for the three
  fixed slots of endpoint 1, see "What still assumes the lamp" on the
  [`Application`] page). Only values of up to four octets can be reported.
