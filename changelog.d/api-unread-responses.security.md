- An API connection whose client takes nothing of its response for ten minutes
  is closed and gives its place back. A slow reader and a quiet event stream
  are not affected. One address (an IPv6 /64) holds at most 512 of the 1024
  places, and a request body has to keep up the minimum rate all along.
