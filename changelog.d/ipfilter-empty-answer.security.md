- A block list URL that answers with something that holds no address range (an
  error page, an empty body) is a failed load: the IP filter keeps the last
  copy. It used to take the answer as an empty list. A local list file you
  emptied yourself is still accepted.
