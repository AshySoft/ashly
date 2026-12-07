(shadow (encode decode) :as base)

(export encode decode)

(fn encode (data)
  (inner hex-encode data))

(fn decode (text)
  (inner hex-decode text))
