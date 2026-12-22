- The last pieces of a download no longer wait for peers that send them below
  4 KiB/s: after 2 minutes another peer is asked too, and a piece taken back
  from a stalled peer is offered to the others first.
