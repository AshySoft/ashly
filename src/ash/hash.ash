(export md5 sha1 sha224 sha256 sha384 sha512 sha512-224 sha512-256 sha3-224 sha3-256 sha3-384
        sha3-512 blake2s blake2b blake3 crc32 adler32 xxh32 xxh64 xxh3 xxh128)

(fn hashed (name data)
  (let ((state (inner hash-start name)))
    (if (or (string? data)
            (int? data)
            (and (vector? data) (= (vector-type data) :uint8))
            (not (type? data :series)))
        (inner hash-feed state data)
        (for (chunk data)
          (inner hash-feed state chunk)))
    (inner hash-end state)))

(fn md5 (data)
  (hashed :md5 data))

(fn sha1 (data)
  (hashed :sha1 data))

(fn sha224 (data)
  (hashed :sha224 data))

(fn sha256 (data)
  (hashed :sha256 data))

(fn sha384 (data)
  (hashed :sha384 data))

(fn sha512 (data)
  (hashed :sha512 data))

(fn sha512-224 (data)
  (hashed :sha512-224 data))

(fn sha512-256 (data)
  (hashed :sha512-256 data))

(fn sha3-224 (data)
  (hashed :sha3-224 data))

(fn sha3-256 (data)
  (hashed :sha3-256 data))

(fn sha3-384 (data)
  (hashed :sha3-384 data))

(fn sha3-512 (data)
  (hashed :sha3-512 data))

(fn blake2s (data)
  (hashed :blake2s data))

(fn blake2b (data)
  (hashed :blake2b data))

(fn blake3 (data)
  (hashed :blake3 data))

(fn crc32 (data)
  (hashed :crc32 data))

(fn adler32 (data)
  (hashed :adler32 data))

(fn xxh32 (data)
  (hashed :xxh32 data))

(fn xxh64 (data)
  (hashed :xxh64 data))

(fn xxh3 (data)
  (hashed :xxh3 data))

(fn xxh128 (data)
  (hashed :xxh128 data))
