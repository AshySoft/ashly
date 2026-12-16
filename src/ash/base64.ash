(shadow (encode decode) :as base)

(export encode decode)

(fn encode (data :url false)
  (inner base64-encode data url))

(fn decode (text :url false)
  (inner base64-decode text url false))
