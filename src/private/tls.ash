(export start given reading writing leave)

(fn bytes (parts...)
  (inner bytes-joined parts))

(fn octets (numbers...)
  (vector :uint8 numbers...))

(fn wide (n width)
  (let ((made ()))
    (for (_ (range 1 width))
      (set made (cons (mod n 256) made)
           n (/ n 256)))
    (octets made...)))

(fn whole (data)
  (reduce (fn (n octet) (+ (* n 256) octet)) data 0))

(fn drawn ()
  (wide (inner urandom 256) 32))

(fn sized (width data)
  (bytes (wide (length data) width) data))

(fn refuse (alert reason)
  (error reason :kind :system :data {:alert alert}))

(fn alerts ()
  {:close-notify 0
   :unexpected-message 10
   :bad-record-mac 20
   :record-overflow 22
   :handshake-failure 40
   :bad-certificate 42
   :unsupported-certificate 43
   :certificate-revoked 44
   :certificate-expired 45
   :certificate-unknown 46
   :illegal-parameter 47
   :unknown-ca 48
   :access-denied 49
   :decode-error 50
   :decrypt-error 51
   :protocol-version 70
   :insufficient-security 71
   :internal-error 80
   :inappropriate-fallback 86
   :user-canceled 90
   :missing-extension 109
   :unsupported-extension 110
   :unrecognized-name 112
   :bad-certificate-status-response 113
   :unknown-psk-identity 115
   :certificate-required 116
   :no-application-protocol 120})

(fn start (socket)
  (let ((started (inner net-started))
        (host (inner net-secure socket))
        (done false))
    (defer (if done () (inner net-close socket)))
    (shaken socket
            (begun (or (if (string? host) (host-name host) host)
                       (inner net-failed socket true "not a host name")))
            started)
    (set done true)
    socket))

(fn host-name (host)
  (and (= (inner byte-length host) (length host))
       (dns-name? (down-case host) :host)
       (if (ends-with? host ".") (slice host :to (- (length host) 1)) host)))

(fn shaken (socket session started)
  (let ((stage (get session :stage)))
    (if (has? '(:hello :open) stage)
        (inner net-sealed socket (put session :owed "") (get session :owed) started)
        ())
    (if (= stage :open)
        (inner net-secured socket)
        (shaken socket (refill socket started) started))))

(fn given (holder wanted read feed)
  (let ((got (call read wanted)))
    (if (= got holder)
        (begin (call feed wanted) (given holder wanted read feed))
        got)))

(fn reading (handle read)
  (given handle (inner net-started) read (fn (started) (refill handle started))))

(fn writing (handle data write)
  (let ((started (inner net-started)))
    (if (= (call write started) handle) (send handle data started) ())
    data))

(fn send (handle data started)
  (for (piece (partition (bytes data) 16_384))
    (let ((session (current handle false))
          (session (if (= (get session :write :sequence) 16_777_215)
                       (rekeyed session 1)
                       session))
          (session (sealed session 23 piece)))
      (inner net-sealed
             handle
             (with session {:owed "" :replied false})
             (get session :owed)
             started))))

(fn leave (handle goodbye)
  (let ((session (inner net-session handle)))
    (if (string? session)
        ()
        (let ((session (if (empty? goodbye) session (sealed session 23 goodbye)))
              (session (sealed session 21 (octets 1 0))))
          (inner net-parting handle (put session :owed "") (get session :owed))))))

(fn current (handle reads)
  (let ((session (inner net-session handle)))
    (if (string? session) (inner net-failed handle reads session) session)))

(fn refill (handle started)
  (let ((session (current handle true))
        (record (inner net-record handle started))
        (next (try (if record
                       (stepped session record)
                       (= (get session :stage) :open)
                       (refuse () "the server closed the connection without ending TLS")
                       (refuse () "the server closed the connection"))
                   (fn (e _)
                     (let ((reason (get e :message))
                           (alert (if (has-key? e :data) (get e :data :alert) :internal-error))
                           (last (if (= alert ())
                                     session
                                     (sealed session 21 (octets 2 (get (alerts) alert))))))
                       (inner net-parting handle reason (get last :owed))
                       (inner net-failed handle true reason)))))
        (kept (with next {:data "" :owed ""})))
    (inner net-opened handle kept (length record) (get next :data) (get next :owed))
    kept))

(fn framed (kind version data)
  (bytes (octets kind 3 version) (sized 2 data)))

(fn change-of-ciphers ()
  (framed 20 3 (octets 1)))

(fn owing (session record)
  (put session :owed (bytes (get session :owed) record)))

(fn sealed (session kind data)
  (let ((keys (get session :write)))
    (if keys
        (owing (put session :write (counted keys)) (protected keys (bytes data (octets kind))))
        (owing session (framed kind 3 data)))))

(fn counted (keys)
  (put keys :sequence (+ (get keys :sequence) 1)))

(fn nonce (keys)
  (inner bits-xor (get keys :iv) (wide (get keys :sequence) 12)))

(fn protected (keys data)
  (let ((header (octets 23 3 3 (wide (+ (length data) 16) 2)...)))
    (bytes header
           (inner tls-seal (get keys :suite :cipher) (get keys :key) (nonce keys) header data))))

(fn unprotected (keys record)
  (let ((header (octets 23 3 3 (nth record 3) (nth record 4)))
        (data (inner tls-open
                     (get keys :suite :cipher)
                     (get keys :key)
                     (nonce keys)
                     header
                     (slice record :from 5)))
        (end (if data (length data) (refuse :bad-record-mac "a record does not decrypt"))))
    (if (> end 16_385) (refuse :record-overflow "a record holds more than TLS allows") ())
    (while (and (> end 0) (= (nth data (- end 1)) 0))
      (dec end))
    (if (or (= end 0) (= (nth data (- end 1)) 20))
        (refuse :unexpected-message "an encrypted record of no kind TLS has")
        ())
    (list (nth data (- end 1)) (slice data :to (- end 1)))))

(fn check-header (record)
  (let ((kind (nth record 0))
        (size (whole (slice record :from 3 :to 5))))
    (if (or (< kind 20) (> kind 24) (not (= (nth record 1) 3)))
        (refuse :decode-error "the server does not speak TLS")
        (>= size 18_432)
        (refuse :decode-error "a record longer than TLS allows")
        (and (= size 0) (not (= kind 23)))
        (refuse :decode-error "an empty record")
        ())))

(fn stepped (session record)
  (check-header record)
  (let ((keys (get session :read))
        (kind (nth record 0))
        (plain (or (not keys)
                   (= kind 20)
                   (and (= kind 21) (= (get session :stage) :extensions))))
        ((kind data) (if plain (list kind (slice record :from 5)) (unprotected keys record)))
        (pending (get session :pending))
        (empties (if (empty? data) (+ (get session :empties) 1) 0))
        (session (with session {:empties empties :read (if plain keys (counted keys))})))
    (if (and (not (= kind 22)) (not (empty? pending)))
        (refuse :unexpected-message "a handshake message broken off by another record")
        (> empties 32)
        (refuse :unexpected-message "too many empty records")
        ())
    (if (= kind 20)
        (changed session data)
        (= kind 21)
        (warned session data)
        (= kind 22)
        (gathered session data)
        (not (= kind 23))
        (refuse :decode-error "a record of no kind TLS has")
        (= (get session :stage) :open)
        (with session {:data data :updates 0})
        (refuse :unexpected-message "data before the handshake is done"))))

(fn changed (session data)
  (let ((changes (+ (get session :changes) 1)))
    (if (and (or (get session :retried) (not (has? '(:hello :open) (get session :stage))))
             (= data (octets 1))
             (<= changes 2))
        (put session :changes changes)
        (refuse :unexpected-message "a change of ciphers out of turn"))))

(fn warned (session data)
  (if (= (length data) 2) () (refuse :decode-error "an alert of the wrong length"))
  (let (([level alert] data)
        (named (find (fn ((_ number)) (= number alert)) (pairs (alerts))))
        (reason (if (= alert 70)
                    "the server does not speak TLS 1.3"
                    (string "the server sent the alert " (if named (first named) alert)))))
    (if (not (has? '(1 2) level))
        (refuse :illegal-parameter reason)
        (and (= alert 0) (= (get session :stage) :open))
        (put session :data false)
        (and (= level 1)
             (or (= alert 90)
                 (and (= (get session :stage) :hello) (not (get session :retried))))
             (< (get session :warnings) 4))
        (put session :warnings (+ (get session :warnings) 1))
        (refuse (if (= level 1) :decode-error ()) reason))))

(fn gathered (session data)
  (let ((short (- (get session :short) (length data)))
        (pending (get session :pending))
        (pending (if (empty? data) pending (cons data pending))))
    (if (> short 0)
        (with session {:pending pending :short short})
        (shaking session (inner bytes-joined (reverse pending)) 0))))

(fn shaking (session joined from)
  (let ((size (- (length joined) from))
        (end (if (< size 4) 4 (+ 4 (whole (slice joined :from (+ from 1) :to (+ from 4))))))
        (next (+ from end)))
    (if (> end 65_539)
        (refuse :decode-error "a handshake message longer than 65,535 bytes")
        (< size end)
        (with session {:pending (if (= size 0) () (list (slice joined :from from)))
                       :short (- end size)})
        (shaking (taken (put session :pending (if (= size end) () (list joined)))
                        (slice joined :from from :to next))
                 joined
                 next))))

(fn taken (session message)
  (let ((handlers {:hello {2 'answered}
                   :extensions {8 'extended}
                   :certificate {13 'requested 11 'certified}
                   :requested {11 'certified}
                   :verify {15 'verified}
                   :finished {20 'finished}
                   :open {4 'ticketed 24 'updated}})
        (stage (get session :stage))
        (kind (nth message 0)))
    (if (has-key? handlers stage kind)
        (call (get handlers stage kind) session message (parts (slice message :from 4)))
        (refuse :unexpected-message "a handshake message out of turn"))))

(fn aligned (session)
  (if (empty? (get session :pending))
      ()
      (refuse :unexpected-message "a handshake message across a change of keys")))

(fn noted (session message)
  (put session :transcript (bytes (get session :transcript) message)))

(fn reader (data short)
  (let ((at 0)
        (size (length data)))
    (fn (count)
      (if (= count :at)
          at
          (= count :next)
          (if (< at size) (nth data at) ())
          (let ((from at)
                (to (if (= count :rest) size (+ at count))))
            (if (> to size) (call short) ())
            (set at to)
            (slice data :from from :to to))))))

(fn done? (read)
  (= (call read :next) ()))

(fn int-in (read width)
  (whole (call read width)))

(fn sized-in (read width)
  (call read (int-in read width)))

(fn parts (data)
  (reader data (fn () (refuse :decode-error "a handshake message cut short"))))

(fn finish (read)
  (if (done? read) () (refuse :decode-error "a handshake message longer than its parts")))

(fn only-in (data part)
  (let ((read (parts data))
        (held (call part read 2)))
    (finish read)
    held))

(fn extensions-in (read)
  (let ((read (parts (sized-in read 2)))
        (found {}))
    (until (done? read)
      (let ((kind (int-in read 2))
            (data (sized-in read 2)))
        (if (has-key? found kind) (refuse :illegal-parameter "an extension sent twice") ())
        (set found (put found kind data))))
    found))

(fn check-offered (extensions offered)
  (for ((kind _) extensions)
    (if (has? offered kind)
        ()
        (refuse :unsupported-extension (string "an extension nobody asked for: " kind)))))

(fn suites ()
  {4866 {:cipher :aes-256-gcm :hash :sha384 :key 32 :size 48}
   4865 {:cipher :aes-128-gcm :hash :sha256 :key 16 :size 32}
   4867 {:cipher :chacha20-poly1305 :hash :sha256 :key 32 :size 32}})

(fn schemes ()
  '{1283 (:p384 :sha384)
    1027 (:p256 :sha256)
    1539 (:p521 :sha512)
    2055 (:ed25519 :sha512)
    2054 (:rsa-pss :sha512)
    2053 (:rsa-pss :sha384)
    2052 (:rsa-pss :sha256)
    1537 (:rsa :sha512)
    1281 (:rsa :sha384)
    1025 (:rsa :sha256)})

(fn numbers (given)
  (sized 2 (inner bytes-joined (map (fn (n) (wide n 2)) given))))

(fn entries (given)
  (sized 2
         (inner bytes-joined
                (map (fn ((number data)) (bytes (wide number 2) (sized 2 data))) given))))

(fn offer (shares)
  (entries (map (fn ((group (_ public))) (list group public)) (pairs shares))))

(fn agreed (group private public)
  (or (if (= group 29)
          (inner tls-agree private public)
          (= (length public) 1_120)
          (let (((hybrid private) private)
                (shared (inner tls-decapsulate hybrid (slice public :to 1_088)))
                (agreed (inner tls-agree private (slice public :from 1_088))))
            (and agreed (bytes shared agreed)))
          false)
      (refuse :illegal-parameter "a key share that does not work")))

(fn groups ()
  '(4588 29))

(fn fresh-shares (group)
  (let ((private (drawn))
        (public (inner tls-share private))
        (shares {29 (list private public)}))
    (if (= group 29)
        shares
        (let (((hybrid share) (inner tls-encapsulation)))
          (with {4588 (list (list hybrid private) (bytes share public))} shares)))))

(fn age (ticket)
  (max 0 (/ (- (inner time) (get ticket :since)) 1_000)))

(fn live? (ticket)
  (< (age ticket) (get ticket :lifetime)))

(fn begun (host)
  (let ((server (down-case (string host)))
        ({:group group :tickets kept} (recalled server))
        (tickets (filter 'live? kept))
        (shares (fresh-shares group))
        (offers (list (list 5 (octets 1 0 0 0 0))
                      (list 10 (numbers (groups)))
                      (list 11 (octets 1 0))
                      (list 13 (numbers (keys (schemes))))
                      (list 23 "")
                      (list 43 (octets 2 3 4))
                      (list 45 (octets 1 1))
                      (list 51 (offer shares))))
        (named (if (string? host)
                   (cons (list 0 (sized 2 (bytes (octets 0) (sized 2 host)))) offers)
                   offers))
        (session {:stage :hello
                  :host host
                  :server server
                  :shares shares
                  :ticket (if (empty? tickets) false (first tickets))
                  :random (drawn)
                  :id (drawn)
                  :offers (sort named :by (fn (_) (inner urandom 32)))
                  :retried false
                  :asked false
                  :transcript ""
                  :pending ()
                  :short 4
                  :owed ""
                  :data ""
                  :read false
                  :write false
                  :empties 0
                  :changes 0
                  :warnings 0}))
    (if (empty? kept) () (remember server :tickets (drop tickets 1)))
    (greeted session 1)))

(fn message (kind data)
  (bytes (octets kind) (sized 3 data)))

(fn claimed (ticket)
  (let ((age (wide (+ (age ticket) (get ticket :add)) 4)))
    (bytes (sized 2 (bytes (sized 2 (get ticket :identity)) age))
           (sized 2 (sized 1 (zeros (get ticket :suite)))))))

(fn bound (hello ticket transcript)
  (let (({:suite suite :secret secret} ticket)
        (end (- (length hello) (get suite :size)))
        (signed (bytes transcript (slice hello :to (- end 3)))))
    (bytes (slice hello :to end) (closing suite (derived suite secret "res binder" "") signed))))

(fn greeted (session version)
  (let (({:ticket ticket :offers offers :transcript transcript} session)
        (hello (message 1
                        (bytes (octets 3 3)
                               (get session :random)
                               (sized 1 (get session :id))
                               (numbers (keys (suites)))
                               (octets 1 0)
                               (entries (if ticket
                                            (append offers (list 41 (claimed ticket)))
                                            offers)))))
        (hello (if ticket (bound hello ticket transcript) hello)))
    (noted (reduce (fn (session piece) (owing session (framed 22 version piece)))
                   (partition hello 16_384)
                   session)
           hello)))

(fn answered (session message read)
  (let ((version (call read 2))
        (random (inner hex-encode (call read 32)))
        (id (sized-in read 1))
        (suite (int-in read 2))
        (compression (int-in read 1))
        (extensions (if (done? read) {} (extensions-in read)))
        (retry (= random "cf21ad74e59a6111be1d8c021e65b891c2a211167abb8c5e079e09e2c8a8339c")))
    (finish read)
    (if (= (if (has-key? extensions 43) (get extensions 43) version) (octets 3 4))
        ()
        (refuse :protocol-version "the server does not speak TLS 1.3"))
    (if (and (= id (get session :id)) (= compression 0) (has-key? (suites) suite))
        ()
        (refuse :illegal-parameter "the server chose what the client did not offer"))
    (check-offered extensions
                   (if retry '(43 44 51) (get session :ticket) '(41 43 51) '(43 51)))
    (aligned session)
    (if retry
        (retried session message suite extensions)
        (keyed session message suite extensions))))

(fn retried (session message suite extensions)
  (let ((cookie (and (has-key? extensions 44) (only-in (get extensions 44) 'sized-in)))
        (group (and (has-key? extensions 51) (only-in (get extensions 51) 'int-in)))
        ({:shares shares :ticket ticket} session)
        (shared (has-key? shares group)))
    (if (get session :retried)
        (refuse :unexpected-message "the server asked for a second hello twice")
        (and group (not (has? (groups) group)))
        (refuse :illegal-parameter "the server asked for a key share the client does not offer")
        (not (or cookie (and group (not shared))))
        (refuse :illegal-parameter
                "the server asked for a second hello no different from the first")
        (and cookie (empty? cookie))
        (refuse :decode-error "an empty cookie")
        ())
    (let ((shares (if group
                      (table group (get (if shared shares (fresh-shares group)) group))
                      shares))
          (offers (map (fn ((kind data)) (list kind (if (= kind 51) (offer shares) data)))
                       (get session :offers)))
          (hash (get (suites) suite :hash))
          (digest (inner tls-digest hash (get session :transcript))))
      (greeted (with session {:shares shares
                              :offers (if cookie (cons (list 44 (sized 2 cookie)) offers) offers)
                              :ticket (and ticket (= (get ticket :suite :hash) hash) ticket)
                              :retried suite
                              :transcript (bytes (message 254 digest) message)
                              :owed (change-of-ciphers)})
               3))))

(fn expanded (suite secret label context size)
  (inner tls-expand
         (get suite :hash)
         secret
         (bytes (wide size 2) (sized 1 (string "tls13 " label)) (sized 1 context))
         size))

(fn derived (suite secret label messages)
  (expanded suite secret label (inner tls-digest (get suite :hash) messages) (get suite :size)))

(fn extracted (suite secret shared)
  (inner tls-extract (get suite :hash) (derived suite secret "derived" "") shared))

(fn zeros (suite)
  (fill :uint8 (get suite :size)))

(fn early (suite shared)
  (inner tls-extract (get suite :hash) (zeros suite) shared))

(fn keys-of (suite secret)
  {:suite suite
   :secret secret
   :key (expanded suite secret "key" "" (get suite :key))
   :iv (expanded suite secret "iv" "" 12)
   :sequence 0})

(fn renewed (keys)
  (let (({:suite suite :secret secret} keys))
    (keys-of suite (expanded suite secret "traffic upd" "" (get suite :size)))))

(fn keyed (session message number extensions)
  (if (has? (list false number) (get session :retried))
      ()
      (refuse :illegal-parameter "the server changed its cipher suite"))
  (if (has-key? extensions 51) () (refuse :missing-extension "the server sent no key share"))
  (let ((read (parts (get extensions 51)))
        (group (int-in read 2))
        (public (sized-in read 2))
        (shares (get session :shares))
        (suite (get (suites) number))
        (ticket (and (has-key? extensions 41) (get session :ticket))))
    (finish read)
    (if (not (has-key? shares group))
        (refuse :illegal-parameter "the server chose a key share the client did not send")
        (and ticket
             (not (and (= (only-in (get extensions 41) 'int-in) 0)
                       (= (get ticket :suite :hash) (get suite :hash)))))
        (refuse :illegal-parameter "the server resumed a session the client did not offer")
        ())
    (let ((shared (agreed group (first (get shares group)) public))
          (session (noted session message))
          (early (if ticket (get ticket :secret) (early suite (zeros suite))))
          (secret (extracted suite early shared))
          (transcript (get session :transcript)))
      (with (if (get session :retried) session (owing session (change-of-ciphers)))
            {:stage :extensions
             :group group
             :ticket ticket
             :secret secret
             :read (keys-of suite (derived suite secret "s hs traffic" transcript))
             :write (keys-of suite (derived suite secret "c hs traffic" transcript))}))))

(fn extended (session message read)
  (let ((extensions (extensions-in read))
        (offered (map 'first (get session :offers))))
    (finish read)
    (check-offered extensions (remove (fn (kind) (has? '(11 23 43 44 51) kind)) offered))
    (for (kind '(0 5))
      (if (and (has-key? extensions kind) (not (empty? (get extensions kind))))
          (refuse :decode-error "an extension longer than its parts")
          ()))
    (noted (put session :stage (if (get session :ticket) :finished :certificate)) message)))

(fn requested (session message read)
  (let ((context (sized-in read 1))
        (extensions (extensions-in read)))
    (finish read)
    (if (not (empty? context))
        (refuse :decode-error "a request for a certificate with a context")
        (not (has-key? extensions 13))
        (refuse :missing-extension "a request for a certificate naming no signature schemes")
        ())
    (noted (with session {:stage :requested :asked true}) message)))

(fn certified (session message read)
  (let ((context (sized-in read 1))
        (read-entries (parts (sized-in read 3)))
        (chain ()))
    (finish read)
    (if (empty? context) () (refuse :decode-error "the server's certificates carry a context"))
    (until (done? read-entries)
      (set chain (cons (sized-in read-entries 3) chain))
      (check-offered (extensions-in read-entries) '(5)))
    (if (empty? chain) (refuse :decode-error "the server sent no certificate") ())
    (noted (with session {:stage :verify :chain (reverse chain)}) message)))

(fn verified (session message read)
  (let ((number (int-in read 2))
        (signature (sized-in read 2))
        (suite (get session :read :suite))
        (digest (inner tls-digest (get suite :hash) (get session :transcript)))
        (signed (bytes (fill :uint8 64 :with 32)
                       "TLS 1.3, server CertificateVerify"
                       (octets 0)
                       digest))
        (server ()))
    (finish read)
    (let ((fault (fault-of (fn ()
                             (set server (vouched (get session :chain)
                                                  (get session :host)
                                                  (trusted)
                                                  (/ (inner time) 1_000_000)))))))
      (if fault
          (let (((_ alert reason) (get (faults) fault)))
            (refuse alert (string "the server's certificate " reason)))
          ()))
    (if (and (has-key? (schemes) number) (not (= (first (get (schemes) number)) :rsa)))
        ()
        (refuse :illegal-parameter "the server signed with a scheme the client did not offer"))
    (if (fault-of (fn ()
                    (check-signature (get server :spki) (get (schemes) number) signed signature)))
        (refuse :decrypt-error "the server did not prove its certificate is its own")
        ())
    (noted (put session :stage :finished) message)))

(fn closing (suite secret transcript)
  (inner tls-extract
         (get suite :hash)
         (expanded suite secret "finished" "" (get suite :size))
         (inner tls-digest (get suite :hash) transcript)))

(fn finished (session message read)
  (let (({:read {:suite suite :secret server} :write {:secret client} :transcript transcript}
         session))
    (if (= (call read :rest) (closing suite server transcript))
        ()
        (refuse :decrypt-error "the server's handshake does not match the client's"))
    (aligned session)
    (let ((transcript (bytes transcript message))
          (secret (extracted suite (get session :secret) (zeros suite)))
          (certificate (if (get session :asked) (message 11 (octets 0 0 0 0)) ""))
          (closed (closing suite client (bytes transcript certificate)))
          (flight (bytes certificate (message 20 closed))))
      (remember (get session :server) :group (get session :group))
      {:stage :open
       :server (get session :server)
       :resumption (derived suite secret "res master" (bytes transcript flight))
       :owed (get (sealed session 22 flight) :owed)
       :read (keys-of suite (derived suite secret "s ap traffic" transcript))
       :write (keys-of suite (derived suite secret "c ap traffic" transcript))
       :data ""
       :empties 0
       :changes 0
       :warnings 0
       :retried false
       :updates 0
       :replied false})))

(fn ticketed (session _ read)
  (let ((lifetime (int-in read 4))
        (add (int-in read 4))
        (nonce (sized-in read 1))
        (identity (sized-in read 2))
        ({:server server :resumption resumption :read {:suite suite}} session)
        (shared (expanded suite resumption "resumption" nonce (get suite :size)))
        (ticket {:identity identity
                 :suite suite
                 :secret (early suite shared)
                 :add add
                 :since (inner time)
                 :lifetime (* 1_000 (min lifetime 604_800))})
        (tickets (cons ticket (get (recalled server) :tickets))))
    (extensions-in read)
    (finish read)
    (if (empty? identity) (refuse :decode-error "an empty ticket") ())
    (if (> (length identity) 32_768)
        ()
        (remember server :tickets (take (filter 'live? tickets) 8)))
    session))

(fn rekeyed (session asks)
  (let ((session (sealed session 22 (message 24 (octets asks)))))
    (put session :write (renewed (get session :write)))))

(fn updated (session _ read)
  (let ((asks (int-in read 1))
        (updates (+ (get session :updates) 1)))
    (finish read)
    (aligned session)
    (if (> updates 32)
        (refuse :unexpected-message "too many changes of keys")
        (> asks 1)
        (refuse :illegal-parameter "a change of keys of no kind TLS has")
        ())
    (let ((session (if (and (= asks 1) (not (get session :replied)))
                       (put (rekeyed session 0) :replied true)
                       session)))
      (with session {:read (renewed (get session :read)) :updates updates}))))

(fn refute (fault)
  (error (string fault) :data {:fault fault}))

(fn fault-of (check)
  (try (begin (call check) false)
       (fn (e _) (if (has-key? e :data) (get e :data :fault) (error (get e :message))))))

(fn faults ()
  '{:not-valid-yet (290 :certificate-expired "is not valid yet")
    :expired (290 :certificate-expired "has expired")
    :wrong-name (280 :bad-certificate "is for another name")
    :distrusted (270 :certificate-unknown "comes from an authority browsers distrust")
    :bad-signature (260 :decrypt-error "or one of its issuers has a bad signature")
    :algorithm-mismatch (250 :certificate-unknown "names two signature algorithms")
    :no-purposes (245 :certificate-unknown "lists no purposes")
    :wrong-purpose (240 :unsupported-certificate "is not for servers")
    :name-not-allowed (230 :certificate-unknown "has a name its issuer may not vouch for")
    :too-many-issuers (220 :certificate-unknown "has more issuers than one of them allows")
    :authority-as-server (210 :certificate-unknown "is an authority's")
    :server-as-authority (210 :certificate-unknown "has an issuer that is no authority")
    :backward-dates (190 :certificate-expired "ends before it starts")
    :bad-mask (180 :certificate-unknown "has an issuer limited to malformed addresses")
    :unsupported-key (150 :decrypt-error "has a key of another kind than its signature")
    :unsupported-signature (140 :decrypt-error "is signed in an unsupported way")
    :unknown-critical (130 :certificate-unknown "has an unknown critical extension")
    :unsupported-version (130 :certificate-unknown "is of an unsupported version")
    :chain-too-long (61 :certificate-unknown "has too long a chain")
    :malformed-name (60 :certificate-unknown "holds a malformed name")
    :malformed-limit (50 :certificate-unknown "has an issuer limited to malformed names")
    :trailing-data (40 :bad-certificate "is malformed")
    :repeated-extension (30 :certificate-unknown "repeats an extension")
    :bad-time (20 :bad-certificate "holds a malformed date")
    :bad-der (10 :bad-certificate "is malformed")
    :too-many-signatures (0 :certificate-unknown "takes too many signature checks")
    :too-many-paths (0 :certificate-unknown "has too many possible chains")
    :too-many-names (0 :certificate-unknown "has too many names to check")
    :unknown-issuer (0 :unknown-ca "has no issuer the system trusts")})

(fn rank (fault)
  (first (get (faults) fault)))

(fn fatal? (fault)
  (has? '(:too-many-signatures :too-many-paths :too-many-names) fault))

(fn der (data)
  (reader data (fn () (refute :bad-der))))

(fn all-of (data fault read)
  (let ((inside (der data))
        (made (call read inside)))
    (if (done? inside) made (refute fault))))

(fn tagged (read)
  (let ((tag (int-in read 1))
        (size (int-in read 1))
        (size (if (< size 128)
                  size
                  (= size 129)
                  (let ((size (int-in read 1))) (and (>= size 128) size))
                  (= size 130)
                  (let ((size (int-in read 2))) (and (>= size 256) size))
                  false)))
    (if size () (refute :bad-der))
    (list tag (call read size))))

(fn field (read tag)
  (let (((found data) (tagged read)))
    (if (= found tag) data (refute :bad-der))))

(fn nested (read tag fault inside)
  (all-of (try (field read tag) (fn (_ _) (refute fault))) fault inside))

(fn bits-in (read)
  (nested read
          3
          :trailing-data
          (fn (read) (if (= (int-in read 1) 0) (call read :rest) (refute :bad-der)))))

(fn small-in (read)
  (let ((data (field read 2))
        (size (length data))
        (last (if (= size 0) 0 (nth data (- size 1)))))
    (if (or (and (= size 1) (< last 128)) (and (= size 2) (= (nth data 0) 0) (> last 127)))
        last
        (refute :bad-der))))

(fn flag-in (read)
  (if (= (call read :next) 1)
      (nested read
              1
              :trailing-data
              (fn (read)
                (let ((octet (int-in read 1)))
                  (if (has? '(0 255) octet) (= octet 255) (refute :bad-der)))))
      false))

(fn certificate (data anchor)
  (let (((signed body algorithm signature)
         (all-of data
                 :trailing-data
                 (fn (read) (nested read 48 :trailing-data 'signed-parts)))))
    (all-of body
            :trailing-data
            (fn (read)
              (nested read
                      160
                      :unsupported-version
                      (fn (read) (if (= (small-in read) 2) () (refute :unsupported-version))))
              (field read 2)
              (if (= (field read 48) algorithm) () (refute :algorithm-mismatch))
              (let ((issuer (field read 48))
                    (validity (field read 48))
                    (subject (field read 48))
                    (spki (field read 48)))
                {:signed signed
                 :algorithm algorithm
                 :signature signature
                 :issuer issuer
                 :validity validity
                 :subject subject
                 :spki spki
                 :extensions (if (done? read) {} (certificate-extensions read anchor))})))))

(fn signed-parts (read)
  (let ((data (call read :rest))
        (again (der data))
        (body (field again 48))
        (signed (slice data :to (call again :at))))
    (let ((parts (list signed body (field again 48) (bits-in again))))
      (if (done? again) parts (refute :trailing-data)))))

(fn certificate-extensions (read anchor)
  (let ((found {}))
    (nested read
            163
            :trailing-data
            (fn (read)
              (nested read
                      48
                      :trailing-data
                      (fn (read)
                        (until (done? read)
                          (nested read
                                  48
                                  :trailing-data
                                  (fn (read) (set found (extension-in read found anchor)))))))))
    found))

(fn extension-in (read found anchor)
  (let ((id (inner hex-encode (field read 6)))
        (critical (flag-in read))
        (data (field read 4))
        (tags {"551d0f" false
               "551d11" 48
               "551d13" 48
               "551d1e" 48
               "551d1f" 48
               "551d25" 48
               "2b06010401d679020402" 4}))
    (if (has-key? found id)
        (refute :repeated-extension)
        (has-key? tags id)
        (let ((tag (get tags id)))
          (put found id (if tag (all-of data :bad-der (fn (read) (field read tag))) data)))
        (and critical (not anchor))
        (refute :unknown-critical)
        found)))

(fn held (holder key)
  (if (has-key? holder key) (get holder key) ()))

(fn extension (certificate id)
  (held (get certificate :extensions) id))

(fn moment-in (read)
  (let ((short (= (call read :next) 23)))
    (nested read
            (if short 23 24)
            :trailing-data
            (fn (read)
              (let ((text (try (call read (if short 13 15)) (fn (_ _) (refute :bad-time)))))
                (moment (if short
                            (bytes (if (< (nth text 0) 53) "20" "19") text)
                            text)))))))

(fn moment (text)
  (let ((digits (map (fn (octet) (- octet 48)) text))
        (pair (fn (at) (+ (* 10 (nth digits at)) (nth digits (+ at 1)))))
        (year (+ (* 100 (call pair 0)) (call pair 2)))
        (month (call pair 4))
        (day (call pair 6))
        (hour (call pair 8))
        (minute (call pair 10))
        (second (call pair 12))
        (through (fn (year) (+ (* 365 year) (/ year 4) (- (/ year 100)) (/ year 400))))
        (before (call through (- year 1)))
        (days (list 31 (- (call through year) before 337) 31 30 31 30 31 31 30 31 30 31)))
    (if (and (every? (fn (digit) (<= 0 digit 9)) (take digits 14))
             (= (nth text 14) 90)
             (>= year 1970)
             (<= 1 month 12)
             (<= 1 day (nth days (- month 1)))
             (< hour 24)
             (< minute 60)
             (< second 60))
        ()
        (refute :bad-time))
    (let ((date (+ before (reduce '+ (take days (- month 1)) 0) day -719_163)))
      (+ (* 86_400 date) (* 3_600 hour) (* 60 minute) second))))

(fn check-standing (certificate now issuing depth)
  (all-of (get certificate :validity)
          :bad-der
          (fn (read)
            (let ((from (moment-in read))
                  (to (moment-in read)))
              (if (> from to)
                  (refute :backward-dates)
                  (< now from)
                  (refute :not-valid-yet)
                  (> now to)
                  (refute :expired)
                  ()))))
  (let ((limits (extension certificate "551d13"))
        (purposes (extension certificate "551d25"))
        (check-role (fn (authority most)
                      (if (and authority (not issuing))
                          (refute :authority-as-server)
                          (and issuing (not authority))
                          (refute :server-as-authority)
                          (and issuing most (> depth most))
                          (refute :too-many-issuers)
                          ()))))
    (if (= limits ())
        (call check-role false false)
        (all-of limits
                :bad-der
                (fn (read)
                  (let ((authority (flag-in read)))
                    (call check-role authority (if (done? read) false (small-in read)))))))
    (if (= purposes ())
        ()
        (empty? purposes)
        (refute :no-purposes)
        (all-of purposes
                :bad-der
                (fn (read)
                  (until (= (inner hex-encode (field read 6)) "2b06010505070301")
                    (if (done? read) (refute :wrong-purpose) ()))
                  (call read :rest))))))

(fn algorithms ()
  '{"06082a8648ce3d040302" (:ecdsa :sha256)
    "06082a8648ce3d040303" (:ecdsa :sha384)
    "06082a8648ce3d040304" (:ecdsa :sha512)
    "06032b6570" (:ed25519 :sha512)
    "06092a864886f70d01010a3034a00f300d06096086480165030402010500a11c301a06092a864886f70d010108300d06096086480165030402010500a203020120"
    (:rsa-pss :sha256)
    "06092a864886f70d01010a3034a00f300d06096086480165030402020500a11c301a06092a864886f70d010108300d06096086480165030402020500a203020130"
    (:rsa-pss :sha384)
    "06092a864886f70d01010a3034a00f300d06096086480165030402030500a11c301a06092a864886f70d010108300d06096086480165030402030500a203020140"
    (:rsa-pss :sha512)
    "06092a864886f70d01010b0500" (:rsa :sha256)
    "06092a864886f70d01010c0500" (:rsa :sha384)
    "06092a864886f70d01010d0500" (:rsa :sha512)
    "06092a864886f70d01010b" (:rsa :sha256)
    "06092a864886f70d01010c" (:rsa :sha384)
    "06092a864886f70d01010d" (:rsa :sha512)})

(fn key-kinds ()
  '{"06072a8648ce3d020106082a8648ce3d030107" :p256
    "06072a8648ce3d020106052b81040022" :p384
    "06072a8648ce3d020106052b81040023" :p521
    "06032b6570" :ed25519
    "06092a864886f70d0101010500" :rsa})

(fn check-signature (spki (family hash) signed signature)
  (let (((id key) (all-of spki
                          :trailing-data
                          (fn (read)
                            (let ((id (field read 48)))
                              (list (inner hex-encode id) (bits-in read))))))
        (kind (if (has-key? (key-kinds) id) (get (key-kinds) id) false))
        (scheme (if (= family :ecdsa) (and (has? '(:p256 :p384 :p521) kind) kind) family)))
    (if (and kind (= kind (if (= scheme :rsa-pss) :rsa scheme)))
        ()
        (refute :unsupported-key))
    (if (inner tls-verify scheme hash key signed signature) () (refute :bad-signature))))

(fn check-chain (path spki spend)
  (if (empty? path)
      ()
      (let (({:algorithm algorithm :signed signed :signature signature :spki own} (first path))
            (id (inner hex-encode algorithm)))
        (call spend :too-many-signatures)
        (if (has-key? (algorithms) id) () (refute :unsupported-signature))
        (check-signature spki (get (algorithms) id) signed signature)
        (check-chain (rest path) own spend))))

(fn purse ()
  (let ((left {:too-many-signatures 100 :too-many-paths 200_000 :too-many-names 250_000}))
    (fn (kind)
      (if (= (get left kind) 0) (refute kind) ())
      (set left (put left kind (- (get left kind) 1))))))

(fn check-trust (spki)
  (if (has? '("2d5f988ee3ceaf696845a34299ca3e05816429cdb5de92427889533175f97b95"
              "616e9a92539c40f454813f7fb8ae4a6db719498495215774f02d8b8b5a615d36"
              "bdf5ab18303069ebc3e3ddbb0fc0613693acef01b2fb7be1a0624aab60fbff0d"
              "b941c7577b918f7b9a9374aff3b02d8eda92545c86adb5b5268d1e121fe58ce2"
              "e8263cea915a92109a29fb497105dceeeb58fa099c2552c4082aff1e1a9a33b2"
              "09f75d128061fcdc6d31d8317ce3fe0aea4dab2c66777ce548858dd23f763ce7"
              "7f09de2d155cc9fbc2dc4585f2c134ea3fc04ea9d9b3e31fa2d6bf9fdc0a02a2"
              "6fc13706463e00b2cd2ae357f86de2441e59d501e322c7a02a531a9871e450f6")
            (inner hex-encode (inner tls-digest :sha256 spki)))
      (refute :distrusted)
      ()))

(fn best-of (fault candidates check)
  (block best
    (for (candidate candidates)
      (let ((found (fault-of (fn () (call check candidate)))))
        (if (or (not found) (fatal? found))
            (return best found)
            (> (rank found) (rank fault))
            (set fault found)
            ())))
    fault))

(fn check-path (path issuers roots now depth spend)
  (let ((head (first path))
        (issuing (not (empty? (rest path)))))
    (check-trust (get head :spki))
    (check-standing head now issuing depth)
    (let ((fault (best-of :unknown-issuer
                          (anchors roots (get head :issuer))
                          (fn (anchor)
                            (check-trust (get anchor :spki))
                            (check-chain path (get anchor :spki) spend)
                            (check-limits path (extension anchor "551d1e") spend))))
          (fault (if (or (not fault) (fatal? fault))
                     fault
                     (best-of fault
                              (filter (fn (issuer) (issues? issuer head path)) issuers)
                              (fn (issuer)
                                (if (keyword? issuer) (refute issuer) ())
                                (call spend :too-many-paths)
                                (if (= (length path) 7) (refute :chain-too-long) ())
                                (check-path (cons issuer path)
                                            issuers
                                            roots
                                            now
                                            (if issuing (+ depth 1) depth)
                                            spend))))))
      (if fault (refute fault) ()))))

(fn issues? (issuer head path)
  (or (keyword? issuer)
      (and (= (get issuer :subject) (get head :issuer))
           (not (any? (fn (held)
                        (and (= (get held :spki) (get issuer :spki))
                             (= (get held :subject) (get issuer :subject))))
                      path)))))

(fn vouched (chain host roots now)
  (let ((server (certificate (first chain) false))
        (issuers (map (fn (data)
                        (let ((issuer ())
                              (fault (fault-of (fn () (set issuer (certificate data false))))))
                          (or fault issuer)))
                      (rest chain))))
    (check-path (list server) issuers roots now 0 (purse))
    (check-name server host)
    server))

(fn check-name (certificate host)
  (block found
    (each-name certificate
               (fn (kind data)
                 (if (if (string? host)
                         (and (= kind :dns) (names? (spelled data) (down-case host)))
                         (and (= kind :address) (= data host)))
                     (return found ())
                     ())))
    (refute :wrong-name)))

(fn names? (name host)
  (and (if (starts-with? name "*.")
           (let ((at (search (slice host :from 1) ".")))
             (and at (= (slice name :from 1) (slice host :from (+ at 1)))))
           (= name host))
       (dns-name? name :certificate)))

(fn spelled (data)
  (down-case (string (map 'character (slice data :to (min (length data) 254)))...)))

(fn dns-name? (name role)
  (let ((labels (split name :separator "."))
        (count (length labels))
        (labels (if (and (= role :certificate) (= (first labels) "*") (> count 2))
                    (rest labels)
                    (and (= role :limit) (= (first labels) "") (> count 1))
                    (rest labels)
                    (and (= role :host) (= (nth labels (- count 1)) "") (> count 1))
                    (take labels (- count 1))
                    labels))
        (last (nth labels (- (length labels) 1))))
    (or (and (= role :limit) (= name ""))
        (and (<= (length name) 253)
             (every? 'label? labels)
             (not (made-of? last "0123456789"))
             (not (and (= role :host)
                       (starts-with? last "0x")
                       (made-of? (slice last :from 2) "0123456789abcdef")))))))

(fn made-of? (text characters)
  (every? (fn (character) (has? characters character)) text))

(fn label? (label)
  (and (<= 1 (length label) 63)
       (made-of? label "abcdefghijklmnopqrstuvwxyz0123456789-_")
       (not (starts-with? label "-"))
       (not (ends-with? label "-"))))

(fn each-name (certificate check)
  (let ((names (extension certificate "551d11")))
    (if (= names ())
        ()
        (let ((read (der names)))
          (until (done? read)
            (call check (name-in read)...))))))

(fn name-in (read)
  (let (((tag data) (tagged read))
        (kinds {129 :mail
                130 :dns
                134 :uri
                135 :address
                136 :registered
                160 :other
                163 :x400
                164 :directory
                165 :party}))
    (if (has-key? kinds tag) (list (get kinds tag) data) (refute :bad-der))))

(fn check-limits (path limits spend)
  (if (empty? path)
      ()
      (begin
        (if (= limits ())
            ()
            (all-of limits
                    :bad-der
                    (fn (read)
                      (let ((allowed (if (= (call read :next) 160) (field read 160) ()))
                            (refused (if (= (call read :next) 161) (field read 161) ()))
                            (check (fn (kind data)
                                     (check-within kind data allowed true spend)
                                     (check-within kind data refused false spend))))
                        (for (certificate path)
                          (each-name certificate check)
                          (call check :directory ()))))))
        (check-limits (rest path) (extension (first path) "551d1e") spend))))

(fn check-within (kind data limits allowing spend)
  (if (= limits ())
      ()
      (let ((read (der limits))
            (held false)
            (missed false))
        (until (done? read)
          (call spend :too-many-names)
          (let (((base limit) (all-of (field read 48) :trailing-data 'name-in)))
            (if (not (= kind base))
                ()
                (not (within? kind data limit allowing))
                (set missed true)
                allowing
                (set held true)
                (refute :name-not-allowed))))
        (if (and allowing missed (not held)) (refute :name-not-allowed) ()))))

(fn within? (kind data limit allowing)
  (if (= kind :dns)
      (dns-within? (spelled data) (spelled limit) allowing)
      (= kind :address)
      (address-within? data limit)
      (has? '(:directory :uri) kind)
      (not allowing)
      (refute :name-not-allowed)))

(fn dns-within? (name limit allowing)
  (if (dns-name? name :certificate) () (refute :malformed-name))
  (if (dns-name? limit :limit) () (refute :malformed-limit))
  (if (= limit "")
      true
      (> (length name) (length limit))
      (ends-with? name (if (starts-with? limit ".") limit (string "." limit)))
      allowing
      (= name limit)
      (names? name limit)))

(fn address-within? (address limit)
  (let ((size (length address))
        (limits (length limit))
        (open false))
    (if (not (has? '(4 16) size))
        (refute :bad-der)
        (has? (list 8 32) limits)
        ()
        (refute :bad-mask))
    (and (= limits (* 2 size))
         (block within
           (for (at (range 0 (- size 1)))
             (let ((mask (nth limit (+ size at)))
                   (differs (inner bits-xor (nth address at) (nth limit at))))
               (if (or (not (has? '(0 128 192 224 240 248 252 254 255) mask))
                       (and open (not (= mask 0))))
                   (refute :bad-mask)
                   (not (= mask 255))
                   (set open true)
                   ())
               (if (= (inner bits-and differs mask) 0) () (return within false))))
           true))))

(fn text-key (data)
  (inner base64-encode data false))

(fn subject-in (read)
  (field read 2)
  (for (_ (range 1 3)) (field read 48))
  (field read 48))

(fn subject-of (data)
  (let ((read (der (field (der (field (der data) 48)) 48))))
    (if (= (call read :next) 160) (tagged read) ())
    (subject-in read)))

(fn rooted (certificates)
  (let ((roots {}))
    (for (data certificates)
      (fault-of (fn ()
                  (let ((subject (text-key (subject-of data))))
                    (set roots (put roots
                                    subject
                                    (distinct (append (held roots subject) data))))))))
    roots))

(fn anchors (roots subject)
  (let ((found ()))
    (for (data (held roots (text-key subject)))
      (let ((fault (fault-of (fn () (set found (cons (certificate data true) found))))))
        (if (= fault :unsupported-version)
            (fault-of (fn () (set found (cons (old-anchor data) found))))
            ())))
    (reverse found)))

(fn old-anchor (data)
  (all-of data
          :bad-der
          (fn (read)
            (nested read
                    48
                    :trailing-data
                    (fn (read)
                      (let ((anchor (nested read
                                            48
                                            :trailing-data
                                            (fn (read)
                                              {:subject (subject-in read)
                                               :spki (field read 48)
                                               :extensions {}}))))
                        (field read 48)
                        (field read 3)
                        anchor))))))

(fn encoded-in (text)
  (let ((lines (string "\n" (replace text (string (character 13)) "\n")))
        (found ())
        (carried ""))
    (for (section (rest (split lines :separator "\n-----BEGIN ")))
      (let ((header (first (split section :separator "\n")))
            (stem (trim header :of (fn (c) (has? " -" c)) :start false))
            (tail (slice header :from (length stem)))
            (label (string stem (first (split tail :separator "-"))))
            (parts (split section :separator (string "\n-----END " label "-----")))
            (body (string carried (slice (first parts) :from (length header))))
            (begins (= (count (is "-") tail) 5))
            (ends (> (length parts) 1)))
        (if (and begins ends (= label "CERTIFICATE"))
            (set found (cons body found))
            ())
        (set carried (if (and begins (not ends)) body ""))))
    (reverse found)))

(fn system-roots ()
  (let (((texts certificates) (inner tls-trusted)))
    (for (encoded (distinct (chain (map 'encoded-in texts))))
      (try (set certificates (cons (inner base64-decode encoded false true) certificates))
           (fn (_ _) ())))
    (rooted certificates)))

(let ((roots false))
  (fn trusted ()
    (if roots () (set roots (system-roots)))
    roots))

(fn recalled (server)
  (let ((servers (known)))
    (if (has-key? servers server) (get servers server) {:group (first (groups)) :tickets ()})))

(fn remember (server key value)
  (let ((servers (put (known) server (put (recalled server) key value))))
    (know (if (> (length servers) 32) (without servers (first (keys servers))) servers))))

(let ((servers {}))
  (fn known () servers)
  (fn know (changed) (set servers changed)))
