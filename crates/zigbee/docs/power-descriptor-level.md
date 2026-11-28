The level field for a battery whose remaining charge is `percentage_x2`
half-percent units, as the Power Configuration cluster's
BatteryPercentageRemaining holds it: the nearest of the four levels R22
2.3.2.4.4 has, by the table [`LEVELS`](Self::LEVELS) (below 16.5 % critical,
below 50 % a third, below 83 % two thirds, full above).

An unknown charge (`0xFF`, nothing measured yet) is above every step of
the table, so [`FULL`](Self::FULL):
R22 has no value for "unknown", and a battery just put in is the likelier
case than one already flat.
