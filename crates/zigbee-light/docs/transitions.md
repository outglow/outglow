The transition times of Level Control (ZCL8 3.10.2.3): OnOffTransitionTime
(0x0010, tenths of a second, 0 by default), OnTransitionTime (0x0012) and
OffTransitionTime (0x0013), each 0xFFFF by default, which means "take
OnOffTransitionTime", and DefaultMoveRate (0x0014, levels a second, 50 by
default; 0xFF moves as fast as the lamp can). On and Toggle take the first
of OnTransitionTime and OnOffTransitionTime, Off and Toggle the first of
OffTransitionTime and OnOffTransitionTime; Move to Level with the time
0xFFFF takes OnOffTransitionTime, Move with the rate 0xFF DefaultMoveRate.
