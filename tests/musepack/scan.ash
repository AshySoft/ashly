(require (ashly os))
(require (ashly file))
(require (ashly bits))

(const sample-rates [44100 48000 37800 32000])

(const profiles
  {0 "No profile" 1 "Unstable/Experimental" 5 "below Telephone" 6 "below Telephone"
   7 "Telephone" 8 "Thumb" 9 "Radio" 10 "Standard" 11 "Xtreme" 12 "Insane"
   13 "BrainDead" 14 "above BrainDead" 15 "above BrainDead"})

(const packets '("SH" "RG" "EI" "SO" "AP" "ST" "CT" "SE"))

(fn little-endian (byte at count)
  (let ((value 0))
    (for (i count)
      (set value (#bits/or value (#bits/<< (call byte (+ at i)) (* 8 i)))))
    value))

(fn big-endian (byte at count)
  (let ((value 0))
    (for (i count)
      (set value (+ (* value 256) (call byte (+ at i)))))
    value))

(fn shape (lead)
  (if (< lead 0x80) '(0 0 0)
      (< lead 0xc2) false
      (< lead 0xe0) '(1 0x80 0xbf)
      (= lead 0xe0) '(2 0xa0 0xbf)
      (= lead 0xed) '(2 0x80 0x9f)
      (< lead 0xf0) '(2 0x80 0xbf)
      (= lead 0xf0) '(3 0x90 0xbf)
      (< lead 0xf4) '(3 0x80 0xbf)
      (= lead 0xf4) '(3 0x80 0x8f)
      false))

(fn character-at (byte at end)
  (let ((lead (call byte at))
        (found (shape lead)))
    (if (not found)
        (list 0xfffd (+ at 1))
        (let (((count low high) found)
              (value (#bits/field lead :to (if (= count 0) 7 (- 6 count))))
              (next (+ at 1)))
          (for (i count)
            (let ((b (if (< next end) (call byte next) -1)))
              (if (or (< b (if (= i 0) low 0x80)) (> b (if (= i 0) high 0xbf)))
                  (return character-at (list 0xfffd next))
                  (set value (+ (* value 64) (- b 0x80))
                       next (+ next 1)))))
          (list value next)))))

(fn text (byte from to)
  (let ((codes ())
        (at from))
    (while (< at to)
      (let (((value next) (character-at byte at to)))
        (set codes (cons value codes)
             at next)))
    (join (map 'character (reverse codes)))))

(fn path-text (path)
  (if (string? path) path (text (partial 'get path) 0 (length path))))

(fn musepack? (name)
  (ends-with? (down-case name) ".mpc"))

(fn rounded (x)
  (let ((scaled (* x 100.0))
        (whole (floor scaled)))
    (/ (if (>= (- scaled whole) 0.5) (+ whole 1.0) whole) 100.0)))

(fn sample-rate (code)
  (if (< code (length sample-rates))
      (get sample-rates code)
      (error (string "not a sample rate code: " code))))

(fn profile (code)
  (if (has-key? profiles code)
      (get profiles code)
      (error (string "not a profile: " code))))

(fn timing (samples rate size)
  (let ((duration (rounded (/ samples rate))))
    (list duration (rounded (/ (* size 8) duration 1000)))))

(fn sv7 (byte size)
  (let ((frames (little-endian byte 4 4))
        (flags (little-endian byte 8 4))
        (track (little-endian byte 12 4))
        (album (little-endian byte 16 4))
        (rate (sample-rate (#bits/field flags :from 16 :to 18)))
        ((duration bit-rate) (timing (* frames 1152.0) rate size)))
    {:sample-rate rate
     :channels 2
     :duration duration
     :bit-rate bit-rate
     :track-gain (rounded (/ (int16 (#bits/field track :from 16 :to 32)) 100.0))
     :track-peak (rounded (/ (#bits/field track :to 16) 65535.0))
     :album-gain (rounded (/ (int16 (#bits/field album :from 16 :to 32)) 100.0))
     :album-peak (rounded (/ (#bits/field album :to 16) 65535.0))
     :profile (profile (#bits/field flags :from 20 :to 24))}))

(fn number-at (byte at)
  (let ((value 0)
        (next at)
        (more true))
    (while more
      (let ((b (call byte next)))
        (set value (+ (* value 128) (#bits/field b :to 7))
             next (+ next 1)
             more (>= b 0x80))))
    (list value next)))

(fn stream-header (byte at size)
  (let (((samples after-samples) (number-at byte (+ at 5)))
        ((_ after-silence) (number-at byte after-samples))
        (rate (sample-rate (#bits/>> (call byte after-silence) 5)))
        (channels (+ (#bits/>> (call byte (+ after-silence 1)) 4) 1))
        ((duration bit-rate) (timing (float64 samples) rate size)))
    {:sample-rate rate
     :channels channels
     :duration duration
     :bit-rate bit-rate}))

(fn gain (n)
  (if (plus? n) (rounded (- 64.82 (/ n 256.0))) 0.0))

(fn peak (n)
  (rounded (/ (pow 10 (/ n 5120.0)) 65535.0)))

(fn replay-gain (byte at)
  {:track-gain (gain (big-endian byte (+ at 1) 2))
   :track-peak (peak (big-endian byte (+ at 3) 2))
   :album-gain (gain (big-endian byte (+ at 5) 2))
   :album-peak (peak (big-endian byte (+ at 7) 2))})

(fn sv8 (byte size)
  (let ((found {})
        (at 4)
        (done false))
    (until done
      (let ((key (text byte at (+ at 2)))
            ((length payload) (number-at byte (+ at 2))))
        (if (not (has? packets key))
            (error (string "not a Musepack packet: " key))
            ())
        (case key
          ("SH" (set found (with found (stream-header byte payload size))))
          ("RG" (set found (with found (replay-gain byte payload))))
          ("EI" (set found (put found :profile (profile (#bits/>> (call byte payload) 4)))
                     done true))
          ("SE" (set done true))
          (("SO" "AP" "ST" "CT") ()))
        (set at (+ at length))))
    found))

(fn stream (path size)
  (let ((byte (partial '#file/byte path))
        (magic (text byte 0 4)))
    (if (= (take magic 3) "MP+") (sv7 byte size)
        (= magic "MPCK") (sv8 byte size)
        (error "not a Musepack file"))))

(fn bytes (path at count)
  (#file/read (fill :uint8 count) path at))

(fn zero-after (byte at)
  (if (= (call byte at) 0) at (zero-after byte (+ at 1))))

(fn items (byte count)
  (let ((found {})
        (at 0))
    (for (_ count)
      (let ((size (little-endian byte at 4))
            (kind (#bits/field (little-endian byte (+ at 4) 4) :from 1 :to 3))
            (key-end (zero-after byte (+ at 8)))
            (key (text byte (+ at 8) key-end))
            (value-end (+ key-end 1 size)))
        (if (or (= kind 0) (= kind 2))
            (set found (put found key (append (if (has-key? found key) (get found key) ())
                                              (split (text byte (+ key-end 1) value-end)
                                                     :separator (character 0))...)))
            ())
        (set at value-end)))
    found))

(fn tags (path size)
  (if (< size 32)
      {}
      (let ((footer (partial 'get (bytes path (- size 32) 32))))
        (if (= (text footer 0 8) "APETAGEX")
            (let ((tag-size (little-endian footer 12 4)))
              (items (partial 'get (bytes path (- size tag-size) (- tag-size 32)))
                     (little-endian footer 16 4)))
            {}))))

(fn scan (path)
  (let ((name (path-text path)))
    (print
     (try (let ((size (#file/size path))
                (header (stream path size)))
            (with {:file name} header {:tags (tags path size)}))
          (fn (e kind) (string name ": " (get e :message)))))))

(fn walk (path)
  (let ((found 0))
    (for (entry (#file/list path))
      (if (#file/directory? entry) (inc found :by (walk entry))
          (musepack? (path-text entry)) (begin (scan entry) (inc found))
          ()))
    found))

(let ((arguments (#os/arguments)))
  (if (= (length arguments) 1)
      (walk (first arguments))
      (error "usage: ashly scan.ash -- directory")))
