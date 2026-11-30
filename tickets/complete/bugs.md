# Completed bugs

- [x] The wake is not good, sometimes sideways. — Wake node tangents now follow the path the mover
      actually travelled (computed in `settle`) instead of the instantaneous heading, which could be
      zero or stale when a swimmer paused or turned and rendered the Kelvin V in an arbitrary
      direction.
