(require (ashly net))
(require (ashly url))
(require (ashly os))
(require (ashly tls))

(export request text lines serve)

(const crlf (string (character 13) (character 10)))

(const breaking (list (character 13) (character 10) (character 0)))

(fn whole? (text)
  (not (any? (fn (c) (has? text c)) breaking)))

(fn field (name value)
  (let ((text (string value)))
    (if (and (whole? name) (whole? text))
        (string name ": " text crlf)
        (error (string "not a header: " (inner culprit (list name text))) :kind :value))))

(fn request (url :method "GET" :headers {} :body () :timeout 30)
  (followed url method headers body timeout 10 (url:parse url)))

(fn kept (headers url origin)
  (let ((parts (url:parse url)))
    (if (and (= (get parts :host) (get origin :host))
             (not (and (= (get origin :scheme) "https") (= (get parts :scheme) "http"))))
        headers
        (collect (filter (fn ((name value))
                           (not (has? '("authorization" "cookie") (down-case (string name)))))
                         (pairs headers))))))

(fn followed (url method headers body timeout left origin)
  (let (((response socket) (exchanged url method (kept headers url origin) body timeout))
        (found (get response :headers)))
    (if (and (> left 0)
             (has? '(301 302 303 307 308) (get response :status))
             (has? '("GET" "HEAD") method)
             (has-key? found "location"))
        (begin
          (net:close socket)
          (followed (url:resolve url (get found "location"))
                    method
                    headers
                    body
                    timeout
                    (- left 1)
                    origin))
        response)))

(fn exchanged (url method headers body timeout)
  (let ((parts (url:parse url))
        (scheme (get parts :scheme)))
    (if (has? '("http" "https") scheme)
        ()
        (error (string "not an http or https URL: " (inner culprit url)) :kind :value))
    (let ((text (head method parts headers body))
          (socket (if timeout
                      (inner net-connect-within (get parts :host) (get parts :port) timeout)
                      (net:connect (get parts :host) (get parts :port)))))
      (if (= scheme "https") (net:tls socket) ())
      (net:write socket text)
      (sent socket body)
      (list (answered socket method) socket))))

(fn host-field (parts)
  (let ((host (get parts :host))
        (written (if (> (length (split host :separator ":")) 1) (string "[" host "]") host))
        (port (get parts :port)))
    (if (= port (if (= (get parts :scheme) "https") 443 80))
        written
        (string written ":" port))))

(fn head (method parts headers body)
  (let ((given (map (fn ((name value)) (list (down-case (string name)) value)) (pairs headers)))
        (named (map 'first given))
        (fields given))
    (flet ((default (name value)
             (if (has? named name) () (set fields (append fields (list name value))))))
      (default "host" (host-field parts))
      (default "user-agent" "ashly")
      (default "accept-encoding" "identity")
      (default "connection" "close")
      (if (stream? body)
          (default "transfer-encoding" "chunked")
          (and (empty? body) (has? '("GET" "HEAD" "DELETE" "OPTIONS" "TRACE") method))
          ()
          (default "content-length" (inner byte-length (if (empty? body) "" body)))))
    (if (whole? method) () (error (string "not a method: " (inner culprit method)) :kind :value))
    (let ((text (string method
                        " "
                        (inner http-target (get parts :path) (get parts :query))
                        " HTTP/1.1"
                        crlf)))
      (for ((name value) fields)
        (set text (string text (field name value))))
      (string text crlf))))

(fn sent (socket body)
  (if (stream? body)
      (begin
        (for (chunk body) (net:write socket (inner http-chunk chunk)))
        (net:write socket (inner http-chunk ())))
      (empty? body)
      ()
      (net:write socket body)))

(fn refused (socket line)
  (net:close socket)
  (error (string "not an HTTP response: " (inner culprit line)) :kind :system))

(fn head-of (socket)
  (tls:reading socket (fn (started) (inner net-head socket started))))

(fn chunk-of (socket end)
  (tls:reading socket (fn (started) (inner net-next socket end started))))

(fn answered (socket method)
  (let ((head (head-of socket)))
    (if (empty? head) (refused socket "") ())
    (let ((status-line (first head))
          (words (split status-line))
          (status (if (and (> (length words) 1) (starts-with? (first words) "HTTP/"))
                      (try (number (nth words 1)) (fn (e kind) false))
                      false)))
      (if (type? status :int) () (refused socket status-line))
      (let ((headers (fields socket (rest head))))
        (let (((kind length) (framing method status headers)))
          (inner net-frame socket kind length))
        {:status status
         :headers headers
         :body (stream (fn (end)
                         (let ((chunk (chunk-of socket end)))
                           (if (= chunk end)
                               (begin (net:close socket) end)
                               chunk))))}))))

(fn fields (socket lines)
  (let ((headers {}))
    (for (line lines)
      (let ((parts (split line :separator ":")))
        (if (< (length parts) 2) (refused socket line) ())
        (let ((name (down-case (trim (first parts))))
              (value (trim (join (rest parts) :separator ":"))))
          (set headers (if (= name "set-cookie")
                           (put headers
                                name
                                (append (if (has-key? headers name) (get headers name) ())
                                        value))
                           (has-key? headers name)
                           (put headers name (string (get headers name) ", " value))
                           (put headers name value))))))
    headers))

(fn framing (method status headers)
  (if (or (= method "HEAD") (< status 200) (has? '(204 304) status))
      '(:length 0)
      (and (has-key? headers "transfer-encoding")
           (ends-with? (down-case (get headers "transfer-encoding")) "chunked"))
      '(:chunked 0)
      (has-key? headers "content-length")
      (list :length (or (number (get headers "content-length")) 0))
      '(:close 0)))

(fn text (response)
  (inner bytes-text (collect (get response :body))))

(fn lines (response)
  (let ((body (get response :body))
        (held ())
        (chunk "")
        (ended false))
    (stream (fn (end)
              (block found
                (while true
                  (let ((split (inner bytes-line held chunk)))
                    (if split
                        (begin
                          (set held ()
                               chunk (nth split 1))
                          (return found (first split)))
                        (empty? chunk)
                        ()
                        (set held (cons chunk held)
                             chunk ""))
                    (if (not ended)
                        (let ((more (call body end)))
                          (if (= more end) (set ended true) (set chunk more)))
                        (empty? held)
                        (return found end)
                        (let ((last (inner bytes-text (reverse held))))
                          (set held ())
                          (return found last))))))))))

(const reasons
       {100 "Continue"
        101 "Switching Protocols"
        200 "OK"
        201 "Created"
        202 "Accepted"
        204 "No Content"
        206 "Partial Content"
        301 "Moved Permanently"
        302 "Found"
        303 "See Other"
        304 "Not Modified"
        307 "Temporary Redirect"
        308 "Permanent Redirect"
        400 "Bad Request"
        401 "Unauthorized"
        403 "Forbidden"
        404 "Not Found"
        405 "Method Not Allowed"
        409 "Conflict"
        410 "Gone"
        413 "Content Too Large"
        415 "Unsupported Media Type"
        429 "Too Many Requests"
        500 "Internal Server Error"
        501 "Not Implemented"
        502 "Bad Gateway"
        503 "Service Unavailable"
        504 "Gateway Timeout"})

(fn serve (listener handler)
  (if (= (type listener) :listener) () (net:accept listener))
  (defer (net:close listener))
  (while true
    (let ((socket (net:accept listener)))
      (defer (net:close socket))
      (try (served socket handler) (fn (e kind) ())))))

(fn served (socket handler)
  (inner net-within socket 30)
  (let ((request (try (asked socket)
                      (fn (e kind) (if (ends-with? (get e :message) ": timed out") :late false)))))
    (if (= request :late)
        ()
        (= request false)
        (respond socket "GET" (built {:status 400}))
        (respond socket (get request :method) (answer handler request)))))

(fn answer (handler request)
  (try (let ((response (call handler request)))
         (if (and (table? response)
                  (type? (if (has-key? response :status) (get response :status) 200) :int))
             (built response)
             (error (string "not a response: " (inner culprit response)) :kind :value)))
       (fn (e kind)
         (os:print-error (string (get e :place) ": " (get e :message)))
         (built {:status 500}))))

(fn asked (socket)
  (let ((head (head-of socket))
        (words (if (empty? head) () (split (first head)))))
    (if (and (= (length words) 3) (starts-with? (nth words 2) "HTTP/"))
        ()
        (error "not an HTTP request" :kind :system))
    (let ((target (url:parse (nth words 1)))
          (headers (fields socket (rest head)))
          (kind (if (and (has-key? headers "transfer-encoding")
                         (ends-with? (down-case (get headers "transfer-encoding")) "chunked"))
                    :chunked
                    :length)))
      (inner net-frame socket kind (if (has-key? headers "content-length")
                                       (or (number (get headers "content-length")) 0)
                                       0))
      {:method (first words)
       :path (get target :path)
       :fields (get target :fields)
       :headers headers
       :body (stream (fn (end) (chunk-of socket end)))})))

(fn built (response)
  (let ((status (if (has-key? response :status) (get response :status) 200))
        (body (if (has-key? response :body) (get response :body) ()))
        (given (if (has-key? response :headers)
                   (map (fn ((name value)) (list (down-case (string name)) value))
                        (pairs (get response :headers)))
                   ()))
        (named (map 'first given))
        (fields given))
    (flet ((default (name value)
             (if (has? named name) () (set fields (append fields (list name value))))))
      (default "date" (inner http-date))
      (default "connection" "close")
      (if (stream? body)
          (default "transfer-encoding" "chunked")
          (default "content-length" (inner byte-length (if (empty? body) "" body)))))
    (let ((text (string "HTTP/1.1 "
                        status
                        " "
                        (if (has-key? reasons status) (get reasons status) "")
                        crlf)))
      (for ((name value) fields)
        (set text (string text (field name value))))
      (list (string text crlf) body))))

(fn respond (socket method (head body))
  (net:write socket head)
  (if (= method "HEAD") () (sent socket body)))
