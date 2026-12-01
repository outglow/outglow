Takes the present values of the configured reports (those of Configure
Reporting, not the application's defaults) as the values last reported: a
change from them is what makes the next report due. An application calls this
when it learns the true state of its device for the first time (a lamp once
the hardware has told it what it shows), so that the difference between its
start-up guess and the truth is not reported as a change.
