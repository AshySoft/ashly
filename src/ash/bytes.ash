(export read write)

(fn read (bytes type at :order :little)
  (inner bytes-read bytes type at order))

(fn write (bytes type at value :order :little)
  (inner bytes-write bytes type at value order))
