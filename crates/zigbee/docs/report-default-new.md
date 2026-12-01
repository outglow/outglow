A default report of `at`, checked as BDB 3.0.1 (6.7) asks: `max_s` is 0
(no periodic report) or 0x003D to 0xFFFE, and `min_s` is not past `max_s`
unless `max_s` is 0. A configuration outside these is a panic, so in a
`const` or `static` (the place for the list
[`Application::default_reports`] returns) it is an error of the build:

```
use zigbee::stack::{Attr, ReportDefault};

const TEMPERATURE: Attr = Attr { ep: 1, cluster: 0x0402, id: 0x0000, mfr: None };
static REPORTS: [ReportDefault; 1] = [ReportDefault::new(TEMPERATURE, 30, 3600, 50)];
```

`ReportDefault` has no other constructor outside this crate.
