(record constant-node at value)

(record local-node at local)

(record lambda-node at lambda)

(record member-node at group member)

(record if-node at forms)

(record case-node at key clauses)

(record begin-node at body)

(record set-node at assignments)

(record let-node at bindings body)

(record for-node at binding body)

(record while-node at test body)

(record flet-node at group functions body)

(record block-node at block body)

(record return-node at block value)

(record try-node at form handler)

(record defer-node at lambda)

(record region-node at body)

(record fn-node at name lambda)

(record macro-node at name lambda)

(record method-node at name signature lambda source)

(record const-node at name value)

(record call-node at callee arguments)

(record spread-node at callee arguments spreads)

(record template-node at template)

(record table-node at keys values)

(record record-node at type fields)

(record missing-node at keyword)

(record path-node at base key place rest)

(record make-node at name keywords values)

(record sticker-node at sticker form)

(record local number name owner captured type typing)

(record named-block number name owner nonlocal)

(record group number owner)

(record lambda at name id group maker written parameters block body result)

(record parameters required rest keys)

(record key keyword local default parts)

(record parts item names defaulted assignments)

(record list-pattern parameters)

(record vector-pattern parameters)

(record table-pattern keys targets)

(record binding at target value)

(record clause values body)

(record assignment local value)

(record global-callee name)

(record local-callee group member)

(record builtin-callee name spreads)

(record constant-template value)

(record unquote-template form)

(record splice-template form)

(record list-template parts shorthand)

(record vector-template parts)

(record set-template parts)

(record table-template keys values)

(record marker-template template splice)

(type-group ordered-pattern list-pattern vector-pattern)

(type-group ordered-template list-template vector-template set-template)

(record ssa-function lambda captures blocks)

(record basic-block number predecessors phis instructions exit successors)

(record instruction number op operands data at)

(record building
  id
  lambda
  result
  checked-at
  endings
  demoted
  captures
  held
  blocks
  current
  emitted
  count
  value
  phis
  replaced
  users
  opened)

(record forming
  (predecessors :default ())
  (sealed :default false)
  (definitions :default {})
  (incomplete :default {})
  (instructions :default ())
  (exit :default false)
  (successors :default ()))

(record opened kind (block :default false) (exit :default false) (context :default :value))

(fn read-analysis ((node locals blocks groups))
  (read node
        {:locals (numbered locals
                           (fn (number (name owner captured type typing))
                             (local :number number
                                    :name name
                                    :owner owner
                                    :captured captured
                                    :type type
                                    :typing typing)))
         :blocks (numbered blocks
                           (fn (number (name owner nonlocal))
                             (named-block :number number
                                          :name name
                                          :owner owner
                                          :nonlocal nonlocal)))
         :groups (numbered groups (fn (number (owner)) (group :number number :owner owner)))}))

(fn numbered (handed made)
  (let ((number -1))
    (collect (map (fn (parts)
                    (set number (+ number 1))
                    (call made number parts))
                  handed)
             :as (vector :any))))

(fn found (known part number)
  (if number (get known part number) false))

(const node-readers
       {:constant (fn (at _ value) (constant-node :at at :value value))
        :local (fn (at known local) (local-node :at at :local (found known :locals local)))
        :lambda (fn (at known lambda) (lambda-node :at at :lambda (lambda-of lambda known)))
        :member (fn (at known group member)
                  (member-node :at at :group (found known :groups group) :member member))
        :if (fn (at known forms) (if-node :at at :forms (all forms known)))
        :case (fn (at known key clauses)
                (case-node :at at
                           :key (read key known)
                           :clauses (map (fn ((values body))
                                           (clause :values values :body (all body known)))
                                         clauses)))
        :begin (fn (at known body) (begin-node :at at :body (all body known)))
        :set (fn (at known assignments)
               (set-node :at at :assignments (assignments assignments known)))
        :let (fn (at known bindings body)
               (let-node :at at
                         :bindings (map (fn (binding) (binding-of binding known)) bindings)
                         :body (all body known)))
        :for (fn (at known binding body)
               (for-node :at at :binding (binding-of binding known) :body (all body known)))
        :while (fn (at known test body)
                 (while-node :at at :test (read test known) :body (all body known)))
        :flet (fn (at known group functions body)
                (flet-node :at at
                           :group (found known :groups group)
                           :functions (map (fn (lambda) (lambda-of lambda known)) functions)
                           :body (all body known)))
        :block (fn (at known named body)
                 (block-node :at at
                             :block (found known :blocks named)
                             :body (all body known)))
        :return (fn (at known named value)
                  (return-node :at at
                               :block (found known :blocks named)
                               :value (read value known)))
        :try (fn (at known form handler)
               (try-node :at at :form (read form known) :handler (read handler known)))
        :defer (fn (at known lambda) (defer-node :at at :lambda (lambda-of lambda known)))
        :region (fn (at known body) (region-node :at at :body (all body known)))
        :fn (fn (at known name lambda) (fn-node :at at :name name :lambda (lambda-of lambda known)))
        :macro (fn (at known name lambda)
                 (macro-node :at at :name name :lambda (lambda-of lambda known)))
        :method (fn (at known name signature lambda source)
                  (method-node :at at
                               :name name
                               :signature signature
                               :lambda (lambda-of lambda known)
                               :source source))
        :const (fn (at known name value) (const-node :at at :name name :value (read value known)))
        :call (fn (at known callee arguments)
                (call-node :at at
                           :callee (callee callee known)
                           :arguments (all arguments known)))
        :spread (fn (at known callee arguments spreads)
                  (spread-node :at at
                               :callee (callee callee known)
                               :arguments (all arguments known)
                               :spreads spreads))
        :template (fn (at known template)
                    (template-node :at at :template (template template known)))
        :table (fn (at known keys values) (table-node :at at :keys keys :values (all values known)))
        :record (fn (at known type fields)
                  (record-node :at at :type type :fields (all fields known)))
        :missing (fn (at _ keyword) (missing-node :at at :keyword keyword))
        :path (fn (at known base key place rest)
                (path-node :at at
                           :base (read base known)
                           :key (read key known)
                           :place place
                           :rest rest))
        :make (fn (at known name keywords values)
                (make-node :at at :name name :keywords keywords :values (all values known)))
        :sticker (fn (at known sticker form)
                   (sticker-node :at at :sticker sticker :form (read form known)))})

(fn read ((kind at parts...) known)
  (call (get node-readers kind) at known parts...))

(fn all (handed known)
  (map (fn (node) (read node known)) handed))

(fn assignments (handed known)
  (map (fn ((local value))
         (assignment :local (found known :locals local) :value (read value known)))
       handed))

(fn binding-of ((at target value) known)
  (binding :at at :target (target target known) :value (read value known)))

(fn lambda-of ((at name id group maker written parameters block body result) known)
  (lambda :at at
          :name name
          :id id
          :group (found known :groups group)
          :maker maker
          :written written
          :parameters (parameters-of parameters known)
          :block (found known :blocks block)
          :body (all body known)
          :result result))

(fn parameters-of ((required rest keys) known)
  (parameters :required (map (fn (handed) (target handed known)) required)
              :rest (found known :locals rest)
              :keys (map (fn ((keyword local default parts))
                           (key :keyword keyword
                                :local (found known :locals local)
                                :default (read default known)
                                :parts (if parts (parts-of parts known) false)))
                         keys)))

(fn parts-of ((item names defaulted assignments) known)
  (parts :item item :names names :defaulted defaulted :assignments (assignments assignments known)))

(const target-readers
       {:name (fn (known local) (found known :locals local))
        :list (fn (known parameters) (list-pattern :parameters (parameters-of parameters known)))
        :vector (fn (known parameters)
                  (vector-pattern :parameters (parameters-of parameters known)))
        :table (fn (known keys targets)
                 (table-pattern :keys keys
                                :targets (map (fn (handed) (target handed known)) targets)))})

(fn target ((kind parts...) known)
  (call (get target-readers kind) known parts...))

(const callee-readers
       {:global (fn (_ name) (global-callee :name name))
        :local (fn (known group member)
                 (local-callee :group (found known :groups group) :member member))
        :builtin (fn (_ name spreads) (builtin-callee :name name :spreads spreads))})

(fn callee ((kind parts...) known)
  (call (get callee-readers kind) known parts...))

(const template-readers
       {:constant (fn (_ value) (constant-template :value value))
        :unquote (fn (known form) (unquote-template :form (read form known)))
        :splice (fn (known form) (splice-template :form (read form known)))
        :list (fn (known parts shorthand)
                (list-template :parts (templates parts known) :shorthand shorthand))
        :vector (fn (known parts) (vector-template :parts (templates parts known)))
        :set (fn (known parts) (set-template :parts (templates parts known)))
        :table (fn (known keys values) (table-template :keys keys :values (templates values known)))
        :marker (fn (known part splice)
                  (marker-template :template (template part known) :splice splice))})

(fn template ((kind parts...) known)
  (call (get template-readers kind) known parts...))

(fn templates (handed known)
  (map (fn (part) (template part known)) handed))

(const calling (builtin-callee :name 'call :spreads false))

(fn ssa-form (analysis)
  (function-of false (list (read-analysis analysis)) () ()))

(fn function-of (lambda body captures endings)
  (let ((block (and lambda (get lambda :block)))
        (result (and lambda (get lambda :result)))
        (parameters (and lambda (get lambda :parameters)))
        (last (first (reverse body)))
        (state (building :id (if lambda (get lambda :id) 0)
                         :lambda lambda
                         :result result
                         :checked-at (get (if (= (type last) 'region-node)
                                              (first (reverse (get last :body)))
                                              last)
                                          :at)
                         :endings (if (and block result) (cons (get block :number) endings) endings)
                         :demoted (demoted (if parameters
                                               (append (parameters-nodes parameters) body...)
                                               body))
                         :captures captures
                         :held {local {} named-block {} group {}}
                         :blocks (vector :any (forming :sealed true))
                         :current 0
                         :emitted ()
                         :count 0
                         :value false
                         :phis {}
                         :replaced {}
                         :users {}
                         :opened ()))
        (state (if parameters
                   (unpacked state
                             parameters
                             '(:argument :rest-arguments :argument-keywords)
                             ()
                             true
                             (get lambda :at))
                   state)))
    (finished (if block
                  (built state (block-node :at (get lambda :at) :block block :body body) :tail)
                  (sequence state body :tail)))))

(fn built (state node context)
  (if (get state :current)
      (let ((state (translated node state context)))
        (if (and (= context :tail) (get state :current)) (returned state) state))
      state))

(fn sequence (state body context)
  (if (empty? (rest body))
      (built state (first body) context)
      (sequence (built state (first body) :effect) (rest body) context)))

(fn evaluated (state nodes)
  (gathered state nodes (fn (state node) (built state node :value))))

(fn gathered (state items f)
  (let ((values ()))
    (for (item items)
      (set state (call f state item)
           values (cons (get state :value) values)))
    (put state :value (reverse values))))

(fn returned (state)
  (let ((at (get state :checked-at))
        (result (get state :result))
        (state (if result (emitted state :check-result (list (get state :value)) result at) state)))
    (ended state :return (list (get state :value)) false () at)))

(fn emitted (state op operands data at)
  (if (get state :current)
      (let ((number (get state :count)))
        (with state
              {:count (+ number 1)
               :value number
               :emitted (cons (instruction :number number
                                           :op op
                                           :operands operands
                                           :data data
                                           :at at)
                              (get state :emitted))}))
      state))

(fn ended (state op operands data successors at)
  (let ((current (get state :current)))
    (if current
        (let ((exit (instruction :number false :op op :operands operands :data data :at at))
              (state (put state
                          :blocks
                          current
                          (with (get state :blocks current)
                                {:instructions (reverse (get state :emitted))
                                 :exit exit
                                 :successors successors}))))
          (with (reduce (fn (state successor)
                          (put state
                               :blocks
                               successor
                               :predecessors (append (get state :blocks successor :predecessors)
                                                     current)))
                        successors
                        state)
                {:current false :emitted ()}))
        state)))

(fn started (state block)
  (with state
        {:current (if (empty? (get state :blocks block :predecessors)) false block)
         :emitted ()
         :value false}))

(fn jumped (state block)
  (ended state :jump () false (list block) false))

(fn forked (state op operands start at)
  (let ((state (ended state op operands false (list start (+ start 1)) at)))
    (started (sealed (sealed state start) (+ start 1)) start)))

(fn fresh (state count)
  (let ((blocks (get state :blocks))
        (state (put state :blocks ())))
    (put state :blocks (append blocks (map (fn (_) (forming)) count)...))))

(fn carried (state join context)
  (let ((current (get state :current)))
    (jumped (if (and current (not (= context :effect)))
                (written-in state (result-key join) current (get state :value))
                state)
            join)))

(fn joined (state join context)
  (result-in (started (sealed state join) join) context))

(fn result-in (state context)
  (let ((current (get state :current)))
    (if (and current (not (= context :effect)))
        (value-in state (result-key current) current)
        state)))

(fn result-key (block)
  (- -1 block))

(fn opening (state open)
  (put state :opened (cons open (get state :opened))))

(fn closing (state)
  (put state :opened (rest (get state :opened))))

(fn reached (state entity at)
  (let ((lambda (get state :lambda))
        (captures (get state :captures))
        (index (position (is entity) captures)))
    (if (not (get state :current))
        state
        (= (get entity :owner) (get state :id))
        (put state :value (get state :held (type entity) (get entity :number)))
        (and lambda (= entity (get lambda :group)))
        (emitted state :own-group () false at)
        index
        (emitted state :captured () index at)
        (emitted (put state :captures (append captures entity))
                 :captured
                 ()
                 (length captures)
                 at))))

(fn captured-values (state entities at)
  (gathered state entities (fn (state entity) (reached state entity at))))

(fn closed (state lambda at)
  (let ((function (function-of lambda (get lambda :body) () (get state :endings)))
        (state (captured-values state (get function :captures) at)))
    (emitted state :closure (get state :value) function at)))

(method translated ([node constant-node] state context)
  (emitted state :constant () (get node :value) (get node :at)))

(method translated ([node local-node] state context)
  (let ((local (get node :local))
        (number (get local :number))
        (at (get node :at)))
    (if (get local :captured)
        (let ((state (reached state local at)))
          (emitted state :get-cell (list (get state :value)) false at))
        (has? (get state :demoted) number)
        (emitted state :get-slot () local at)
        (value-in state number (get state :current)))))

(method translated ([node lambda-node] state context)
  (closed state (get node :lambda) (get node :at)))

(method translated ([node member-node] state context)
  (let ((at (get node :at))
        (state (reached state (get node :group) at)))
    (emitted state :member (list (get state :value)) (get node :member) at)))

(method translated ([node if-node] state context)
  (let ((join (length (get state :blocks))))
    (joined (chosen (fresh state 1) (get node :forms) context join (get node :at)) join context)))

(fn chosen (state forms context join at)
  (if (empty? (rest forms))
      (carried (built state (first forms) context) join context)
      (let ((then (length (get state :blocks)))
            (state (built (fresh state 2) (first forms) :value))
            (state (forked state :branch (list (get state :value)) then at))
            (state (carried (built state (nth forms 1) context) join context)))
        (chosen (started state (+ then 1)) (drop forms 2) context join at))))

(method translated ([node case-node] state context)
  (let ((clauses (get node :clauses))
        (start (length (get state :blocks)))
        (join (+ start (length clauses)))
        (targets (map (fn (index) (+ start index)) (length clauses)))
        (state (built (fresh state (+ (length clauses) 1)) (get node :key) :value))
        (state (ended state
                      :switch
                      (list (get state :value))
                      (map (fn (clause) (get clause :values)) clauses)
                      targets
                      (get node :at)))
        (state (reduce 'sealed targets state))
        (state (reduce (fn (state (clause target))
                         (carried (sequence (started state target) (get clause :body) context)
                                  join
                                  context))
                       (zip clauses targets)
                       state)))
    (joined state join context)))

(method translated ([node begin-node] state context)
  (sequence state (get node :body) context))

(method translated ([node set-node] state context)
  (reduce (fn (state assignment)
            (let ((local (get assignment :local))
                  (state (built state (get assignment :value) :value))
                  (state (checked state local (get state :value) false (get node :at)))
                  (value (get state :value)))
              (put (placed state local value (get node :at) false) :value value)))
          (get node :assignments)
          state))

(method translated ([node let-node] state context)
  (sequence (reduce (fn (state binding)
                      (node-bound state
                                  (get binding :target)
                                  (get binding :value)
                                  false
                                  (get binding :at)))
                    (get node :bindings)
                    state)
            (get node :body)
            context))

(method translated ([node for-node] state context)
  (let ((binding (get node :binding))
        (at (get binding :at))
        (header (length (get state :blocks)))
        (state (built (fresh state 3) (get binding :value) :value))
        (state (emitted state :walk (list (get state :value)) false at))
        (walker (get state :value))
        (state (emitted (started (jumped state header) header) :next (list walker) false at))
        (state (emitted (forked state :branch (list (get state :value)) (+ header 1) at)
                        :item
                        (list walker)
                        false
                        at))
        (state (bound (get binding :target) state (get state :value) false at)))
    (looped (sequence state (get node :body) :effect) header context (get node :at))))

(method translated ([node while-node] state context)
  (let ((header (length (get state :blocks)))
        (at (get node :at))
        (state (built (started (jumped (fresh state 3) header) header) (get node :test) :value))
        (state (forked state :branch (list (get state :value)) (+ header 1) at)))
    (looped (sequence state (get node :body) :effect) header context at)))

(fn looped (state header context at)
  (let ((state (started (sealed (jumped state header) header) (+ header 2))))
    (if (= context :effect) state (emitted state :constant () () at))))

(method translated ([node flet-node] state context)
  (let ((at (get node :at))
        (endings (get state :endings))
        (captures ())
        (functions (map (fn (lambda)
                          (let ((function (function-of lambda (get lambda :body) captures endings)))
                            (set captures (get function :captures))
                            function))
                        (get node :functions)))
        (state (captured-values state captures at))
        (state (emitted state
                        :group
                        (get state :value)
                        (map (fn (function) (put function :captures captures)) functions)
                        at))
        (state (put state :held 'group (get node :group :number) (get state :value))))
    (sequence state (get node :body) context)))

(method translated ([node block-node] state context)
  (let ((block (get node :block))
        (at (get node :at))
        (start (length (get state :blocks))))
    (if (get block :nonlocal)
        (let ((inner (if (= context :effect) :effect :value))
              (state (emitted (fresh state 4) :tag () block at))
              (state (forked (put state :held 'named-block (get block :number) (get state :value))
                             :catch
                             (list (get state :value))
                             start
                             at))
              (state (opening state
                              (opened :kind :block :block block :exit (+ start 2) :context inner)))
              (state (closing (sequence state (get node :body) inner)))
              (state (started (sealed (carried state (+ start 2) inner) (+ start 2)) (+ start 2)))
              (state (carried (result-in (emitted state :uncatch () false at) inner)
                              (+ start 3)
                              inner))
              (state (emitted (started state (+ start 1)) :thrown () block at))
              (state (if (has? (get state :endings) (get block :number))
                         (ended state :return (list (get state :value)) false () at)
                         state)))
          (joined (carried state (+ start 3) inner) (+ start 3) inner))
        (let ((state (opening (fresh state 1)
                              (opened :kind :block :block block :exit start :context context)))
              (state (closing (sequence state (get node :body) context))))
          (joined (carried state start context) start context)))))

(method translated ([node return-node] state context)
  (let ((block (get node :block))
        (at (get node :at))
        (opens (get state :opened))
        (crossed (take-while (fn (open) (not (= (get open :block) block))) opens))
        (target (drop opens (length crossed))))
    (if (or (empty? target) (any? (fn (open) (= (get open :kind) :region)) crossed))
        (let ((state (built state (get node :value) :value))
              (value (get state :value))
              (state (reached state block at)))
          (ended state
                 :throw
                 (list (get state :value) value)
                 (has? (get state :endings) (get block :number))
                 ()
                 at))
        (returned-to state (first target) crossed (get node :value) at))))

(fn returned-to (state open crossed node at)
  (let ((ending (has? (get state :endings) (get open :block :number)))
        (catches (count (fn (open)
                          (or (= (get open :kind) :try)
                              (and (= (get open :kind) :block) (get open :block :nonlocal))))
                        (if ending (cons open crossed) crossed)))
        (stickers (count (fn (open) (= (get open :kind) :sticker)) crossed))
        (checked-at (get state :checked-at)))
    (if (and (= (get open :context) :tail) (= catches 0) (= stickers 0))
        (put (built (put state :checked-at at) node :tail) :checked-at checked-at)
        (let ((state (built state node :value))
              (value (get state :value))
              (state (if (> stickers 0) (emitted state :unstick () stickers at) state))
              (state (put (reduce (fn (state _) (emitted state :uncatch () false at)) catches state)
                          :value
                          value)))
          (if ending
              (put (returned (put state :checked-at at)) :checked-at checked-at)
              (carried state (get open :exit) (get open :context)))))))

(method translated ([node try-node] state context)
  (let ((at (get node :at))
        (start (length (get state :blocks)))
        (state (built (fresh state 3) (get node :handler) :value))
        (handler (get state :value))
        (state (opening (forked state :try (list handler) start at) (opened :kind :try)))
        (state (closing (built state (get node :form) (if (= context :effect) :effect :value))))
        (value (get state :value))
        (state (put (emitted state :uncatch () false at) :value value))
        (state (if (= context :tail) (returned state) (carried state (+ start 2) context)))
        (state (emitted (started state (+ start 1)) :caught () :error at))
        (error (get state :value))
        (state (emitted state :caught () :kind at))
        (state (called state
                       :call
                       (list handler error (get state :value))
                       (call-data calling false context)
                       at)))
    (joined (carried state (+ start 2) context) (+ start 2) context)))

(method translated ([node defer-node] state context)
  (let ((at (get node :at))
        (state (closed state (get node :lambda) at)))
    (emitted state :defer (list (get state :value)) false at)))

(method translated ([node region-node] state context)
  (let ((at (get node :at))
        (state (opening (emitted state :enter-region () false at) (opened :kind :region)))
        (state (closing (sequence state (get node :body) (if (= context :effect) :effect :value))))
        (value (get state :value)))
    (put (emitted state :leave-region () false at) :value value)))

(method translated ([node fn-node] state context)
  (defining state node :define-fn (get node :name)))

(method translated ([node macro-node] state context)
  (defining state node :define-macro (get node :name)))

(method translated ([node method-node] state context)
  (defining state
            node
            :define-method
            {:name (get node :name) :signature (get node :signature) :source (get node :source)}))

(fn defining (state node op data)
  (let ((at (get node :at))
        (state (closed state (get node :lambda) at)))
    (emitted state op (list (get state :value)) data at)))

(method translated ([node const-node] state context)
  (let ((state (built state (get node :value) :value)))
    (emitted state :define-const (list (get state :value)) (get node :name) (get node :at))))

(method translated ([node call-node] state context)
  (invoked state node false context))

(method translated ([node spread-node] state context)
  (invoked state node (get node :spreads) context))

(fn invoked (state node spread context)
  (let ((callee (get node :callee))
        (at (get node :at))
        (state (evaluated state (get node :arguments)))
        (arguments (get state :value))
        (state (if (= (type callee) 'local-callee)
                   (let ((state (reached state (get callee :group) at)))
                     (put state :value (cons (get state :value) arguments)))
                   (put state :value arguments))))
    (called state :call (get state :value) (call-data callee spread context) at)))

(fn call-data (callee spread context)
  {:callee callee
   :spread spread
   :tail (and (= context :tail)
              (or (not (= (type callee) 'builtin-callee))
                  (has? '(call expand) (get callee :name))))})

(fn called (state op operands data at)
  (let ((state (emitted state op operands data at)))
    (if (get data :tail) (ended state :return (list (get state :value)) false () at) state)))

(method translated ([node template-node] state context)
  (templated (get node :template) state (get node :at)))

(method translated ([node table-node] state context)
  (let ((values (get node :values))
        (state (evaluated state values)))
    (emitted state
             :build
             (get state :value)
             {:kind :table :keys (get node :keys) :spliced (map (always false) values)}
             (get node :at))))

(method translated ([node record-node] state context)
  (let ((state (evaluated state (get node :fields))))
    (emitted state :record (get state :value) (get node :type) (get node :at))))

(method translated ([node missing-node] state context)
  (emitted state :missing () (get node :keyword) (get node :at)))

(method translated ([node path-node] state context)
  (let ((state (evaluated state (list (get node :base) (get node :key)))))
    (emitted state
             :path
             (get state :value)
             {:place (get node :place) :rest (get node :rest)}
             (get node :at))))

(method translated ([node make-node] state context)
  (let ((state (evaluated state (get node :values))))
    (called state
            :make
            (get state :value)
            {:name (get node :name) :keywords (get node :keywords) :tail (= context :tail)}
            (get node :at))))

(method translated ([node sticker-node] state context)
  (let ((at (get node :at))
        (form (get node :form))
        (tail (and (= context :tail) (not (escapes? form ()))))
        (state (emitted state :reach () {:sticker (get node :sticker) :tail tail} at)))
    (if tail
        (built state form :tail)
        (let ((state (closing (built (opening state (opened :kind :sticker)) form :value)))
              (value (get state :value)))
          (put (emitted state :stick (list value) false at) :value value)))))

(method templated ([template constant-template] state at)
  (emitted state :constant () (get template :value) at))

(method templated ([template unquote-template] state at)
  (built state (get template :form) :value))

(method templated ([template list-template] state at)
  (assembled state (get template :parts) (if (get template :shorthand) :shorthand :list) () at))

(method templated ([template vector-template] state at)
  (assembled state (get template :parts) :vector () at))

(method templated ([template set-template] state at)
  (assembled state (get template :parts) :set () at))

(method templated ([template table-template] state at)
  (assembled state (get template :values) :table (get template :keys) at))

(fn assembled (state parts kind keys at)
  (let ((state (gathered state parts (fn (state part) (filled part state at)))))
    (emitted state
             :build
             (get state :value)
             {:kind kind
              :keys keys
              :spliced (map (fn (part) (has? '(splice-template marker-template) (type part)))
                            parts)}
             at)))

(method filled ([part splice-template] state at)
  (built state (get part :form) :value))

(method filled ([part marker-template] state at)
  (let ((state (assembled state (list (get part :template)) :list () at)))
    (emitted state :markers (list (get state :value)) (get part :splice) at)))

(method filled (part state at)
  (templated part state at))

(fn checked (state local value called at)
  (if (get local :type)
      (emitted state :check (list value) {:local local :called called} at)
      (put state :value value)))

(fn placed (state local value at binding)
  (let ((number (get local :number)))
    (if (get local :captured)
        (if binding
            (let ((state (emitted state :make-cell (list value) false at)))
              (put state :held 'local number (get state :value)))
            (let ((state (reached state local at)))
              (emitted state :set-cell (list (get state :value) value) false at)))
        (has? (get state :demoted) number)
        (emitted state :set-slot (list value) local at)
        (written-in state number (get state :current) value))))

(fn node-bound (state target node called at)
  (let ((state (built state node :value)))
    (bound target state (get state :value) called at)))

(fn part-bound (state target op operands data called at)
  (let ((state (emitted state op operands data at)))
    (bound target state (get state :value) called at)))

(method bound ([target local] state value called at)
  (let ((state (checked state target value (= (get target :typing) :parameter) at)))
    (placed state target (get state :value) at true)))

(method bound ([target list-pattern] state value called at)
  (matched state (get target :parameters) value false called at))

(method bound ([target vector-pattern] state value called at)
  (matched state (get target :parameters) value true called at))

(method bound ([target table-pattern] state value called at)
  (reduce (fn (state (key target)) (part-bound state target :entry (list value) key called at))
          (zip (get target :keys) (get target :targets))
          (emitted state :match-table (list value) {:keys (get target :keys) :called called} at)))

(fn matched (state parameters value vector called at)
  (let ((keys (get parameters :keys))
        (tail (if (not (empty? keys)) :keys (get parameters :rest) :rest :none))
        (data {:required (length (get parameters :required))
               :tail tail
               :vector vector
               :called called}))
    (unpacked (emitted state :match (list value) data at)
              parameters
              '(:element :elements :element-keywords)
              (list value)
              called
              at)))

(fn unpacked (state parameters (part rest-part keywords) operands called at)
  (let ((required (get parameters :required))
        (rest (get parameters :rest))
        (keys (get parameters :keys))
        (n (length required))
        (state (gathered state n (fn (state index) (emitted state part operands index at))))
        (parts (get state :value))
        (state (if rest (part-bound state rest rest-part operands n called at) state))
        (state (if (empty? keys) state (emitted state keywords operands n at)))
        (window (get state :value))
        (state (reduce (fn (state (target value)) (bound target state value called at))
                       (zip required parts)
                       state)))
    (if (empty? keys)
        state
        (reduce (fn (state key) (key-bound state key window called at))
                keys
                (emitted state :check-keywords (list window) {:keys keys :called called} at)))))

(fn key-bound (state key window called at)
  (let ((parts (get key :parts))
        (keyword (get key :keyword))
        (given (length (get state :blocks)))
        (join (+ given 2))
        (state (if parts
                   (emitted (fresh state 3) :whole (list window) key at)
                   (emitted (fresh state 3) :passed? (list window) keyword at)))
        (whole (get state :value))
        (state (forked state :branch (list whole) given at))
        (state (carried (if parts
                            (put state :value whole)
                            (emitted state :passed (list window) keyword at))
                        join
                        :value))
        (state (built (started state (+ given 1)) (get key :default) :value))
        (state (if parts (emitted state :fill (list (get state :value) window) key at) state))
        (state (joined (carried state join :value) join :value))
        (state (bound (get key :local) state (get state :value) called at)))
    (reduce (fn (state assignment)
              (node-bound state (get assignment :local) (get assignment :value) called at))
            (if parts (get parts :assignments) ())
            state)))

(fn finished (state)
  (let ((formed (get state :blocks))
        (kept (filter (fn (number)
                        (or (= number 0) (not (empty? (get formed number :predecessors)))))
                      (collect (length formed))))
        (renumbered (table (chain (zip kept (collect (length kept))))...))
        (replaced (get state :replaced))
        (phis (reduce (fn (grouped (number phi))
                        (let ((block (get phi :data)))
                          (if (has-key? replaced number)
                              grouped
                              (put grouped
                                   block
                                   (cons phi
                                         (if (has-key? grouped block) (get grouped block) ()))))))
                      (get state :phis)
                      {}))
        (blocks (map (fn (old)
                       (formed-block state
                                     old
                                     (get formed old)
                                     renumbered
                                     (if (has-key? phis old) (get phis old) ())))
                     kept)))
    (ssa-function :lambda (get state :lambda)
                  :captures (get state :captures)
                  :blocks (collect blocks :as (vector :any)))))

(fn formed-block (state old block renumbered phis)
  (let ((resolve (fn (instruction)
                   (put instruction
                        :operands
                        (map (partial resolved state) (get instruction :operands))))))
    (basic-block :number (get renumbered old)
                 :predecessors (map (partial get renumbered) (get block :predecessors))
                 :phis (map (fn (phi) (put (call resolve phi) :data false)) (reverse phis))
                 :instructions (map resolve (get block :instructions))
                 :exit (call resolve (get block :exit))
                 :successors (map (partial get renumbered) (get block :successors)))))

(fn resolved (state value)
  (let ((replaced (get state :replaced)))
    (while (has-key? replaced value)
      (set value (get replaced value)))
    value))

(fn value-in (state key block)
  (read-through state key (list (list :read block ()))))

(fn read-through (state key frames)
  (until (empty? frames)
    (let (((kind place left) (first frames)))
      (set frames (rest frames))
      (case kind
        (:read (let ((predecessors (get state :blocks place :predecessors)))
                 (if (has-key? (get state :blocks place :definitions) key)
                     (set state (put state
                                     :value
                                     (resolved state (get state :blocks place :definitions key))))
                     (not (get state :blocks place :sealed))
                     (let ((phi (get state :count)))
                       (set state (put (phi-placed state key place)
                                       :blocks
                                       place
                                       :incomplete
                                       key
                                       phi)))
                     (= (length predecessors) 1)
                     (set frames (append (list (list :read (first predecessors) ())
                                               (list :copy place ()))
                                         frames...))
                     (let ((phi (get state :count)))
                       (set state (phi-placed state key place))
                       (set frames (append (list (list :gather phi predecessors)
                                                 (list :copy place ()))
                                           frames...))))))
        (:copy (set state (written-in state key place (get state :value))))
        (:gather (if (empty? left)
                     (set state (trivial-removed state place))
                     (set frames (append (list (list :read (first left) ())
                                               (list :append place (rest left)))
                                         frames...))))
        (:append (let ((operand (get state :value)))
                   (set state (put state
                                   :phis
                                   place
                                   :operands (append (get state :phis place :operands) operand)))
                   (if (has-key? (get state :phis) operand)
                       (set state (put state :users operand (cons place (users-of state operand))))
                       ())
                   (set frames (cons (list :gather place left) frames)))))))
  state)

(fn written-in (state key block value)
  (if block (put state :blocks block :definitions key value) state))

(fn phi-placed (state key block)
  (let ((number (get state :count)))
    (written-in (with (put state
                           :phis
                           number
                           (instruction :number number :op :phi :operands () :data block :at false))
                      {:count (+ number 1) :value number})
                key
                block
                number)))

(fn users-of (state phi)
  (if (has-key? (get state :users) phi) (get state :users phi) ()))

(fn trivial-removed (state phi)
  (let ((waiting (list phi)))
    (until (empty? waiting)
      (let ((next (first waiting))
            (same (if (has-key? (get state :replaced) next) next (sole state next))))
        (set waiting (rest waiting))
        (if (or (= same next) (= same false))
            ()
            (let ((users (remove (is next) (users-of state next))))
              (set state (put state :replaced next same))
              (if (has-key? (get state :phis) same)
                  (set state (put state :users same (append (users-of state same) users...)))
                  ())
              (set waiting (append users waiting...))))))
    (put state :value (resolved state phi))))

(fn sole (state phi)
  (let ((same false))
    (for (operand (get state :phis phi :operands))
      (let ((operand (resolved state operand)))
        (if (or (= operand same) (= operand phi))
            ()
            same
            (return sole phi)
            (set same operand))))
    same))

(fn sealed (state block)
  (reduce (fn (state (key phi))
            (read-through state
                          key
                          (list (list :gather phi (get state :blocks block :predecessors)))))
          (get state :blocks block :incomplete)
          (put state :blocks block :sealed true)))

(fn demoted (nodes)
  (let ((at 0)
        (reads {})
        (bound {})
        (sets ())
        (protected ())
        (loops ()))
    (flet ((visit (node)
             (let ((start at)
                   (kind (type node)))
               (set at (+ at 1))
               (if (= kind 'local-node)
                   (let ((number (get node :local :number)))
                     (set reads (put reads
                                     number
                                     (cons start
                                           (if (has-key? reads number) (get reads number) ())))))
                   (= kind 'set-node)
                   (for (assignment (get node :assignments))
                     (set sets (cons (list (get assignment :local) start) sets)))
                   (has? '(let-node for-node) kind)
                   (for (binding (if (= kind 'let-node)
                                     (get node :bindings)
                                     (list (get node :binding))))
                     (for (local (target-locals (get binding :target)))
                       (set bound (put bound (get local :number) start))))
                   ())
               (if (= kind 'try-node)
                   (begin
                     (visit (get node :handler))
                     (let ((from at))
                       (visit (get node :form))
                       (set protected (cons (list from (- at 1)) protected))))
                   (begin
                     (for (part (nodes-in node))
                       (visit part))
                     (if (and (= kind 'block-node) (get node :block :nonlocal))
                         (set protected (cons (list (+ start 1) (- at 1)) protected))
                         ())))
               (if (has? '(while-node for-node) kind)
                   (set loops (cons (list start (- at 1)) loops))
                   ()))))
      (for (node nodes)
        (visit node)))
    (let ((demoted #{}))
      (for ((local set-at) sets)
        (let ((number (get local :number))
              (read (if (has-key? reads number) (get reads number) ()))
              (from (if (has-key? bound number) (get bound number) -1)))
          (if (and (not (has? demoted number))
                   (not (get local :captured))
                   (any? (fn (span) (read-after? span set-at read from loops)) protected))
              (set demoted (append demoted number))
              ())))
      demoted)))

(fn read-after? ((start end) set-at read from loops)
  (and (<= start set-at end)
       (or (any? (fn (at) (> at end)) read)
           (any? (fn ((outer-start outer-end))
                   (and (< from outer-start)
                        (<= outer-start start)
                        (<= end outer-end)
                        (any? (fn (at) (<= outer-start at outer-end)) read)))
                 loops))))

(method target-locals ([target local])
  (list target))

(method target-locals ([target table-pattern])
  (chain (map 'target-locals (get target :targets))))

(method target-locals ([target ordered-pattern])
  (let ((parameters (get target :parameters))
        (rest (get parameters :rest)))
    (append (chain (map 'target-locals (get parameters :required)))
            (if rest (list rest) ())...
            (map (fn (key) (get key :local)) (get parameters :keys))...)))

(fn escapes? (node inside)
  (if (= (type node) 'return-node)
      (or (not (has? inside (get node :block :number))) (escapes? (get node :value) inside))
      (let ((inside (if (= (type node) 'block-node)
                        (cons (get node :block :number) inside)
                        inside)))
        (any? (fn (part) (escapes? part inside)) (nodes-in node)))))

(method nodes-in (node)
  ())

(method nodes-in ([node if-node])
  (get node :forms))

(method nodes-in ([node case-node])
  (cons (get node :key) (chain (map (fn (clause) (get clause :body)) (get node :clauses)))))

(method nodes-in ([node begin-node])
  (get node :body))

(method nodes-in ([node set-node])
  (map (fn (assignment) (get assignment :value)) (get node :assignments)))

(method nodes-in ([node let-node])
  (append (chain (map 'binding-nodes (get node :bindings))) (get node :body)...))

(method nodes-in ([node for-node])
  (append (binding-nodes (get node :binding)) (get node :body)...))

(method nodes-in ([node while-node])
  (cons (get node :test) (get node :body)))

(method nodes-in ([node flet-node])
  (get node :body))

(method nodes-in ([node block-node])
  (get node :body))

(method nodes-in ([node return-node])
  (list (get node :value)))

(method nodes-in ([node try-node])
  (list (get node :handler) (get node :form)))

(method nodes-in ([node region-node])
  (get node :body))

(method nodes-in ([node const-node])
  (list (get node :value)))

(method nodes-in ([node call-node])
  (get node :arguments))

(method nodes-in ([node spread-node])
  (get node :arguments))

(method nodes-in ([node template-node])
  (template-nodes (get node :template)))

(method nodes-in ([node table-node])
  (get node :values))

(method nodes-in ([node record-node])
  (get node :fields))

(method nodes-in ([node path-node])
  (list (get node :base) (get node :key)))

(method nodes-in ([node make-node])
  (get node :values))

(method nodes-in ([node sticker-node])
  (list (get node :form)))

(fn binding-nodes (binding)
  (cons (get binding :value) (target-nodes (get binding :target))))

(method target-nodes (target)
  ())

(method target-nodes ([target ordered-pattern])
  (parameters-nodes (get target :parameters)))

(method target-nodes ([target table-pattern])
  (chain (map 'target-nodes (get target :targets))))

(fn parameters-nodes (parameters)
  (append (chain (map 'target-nodes (get parameters :required)))
          (map (fn (key) (get key :default)) (get parameters :keys))...))

(method template-nodes (template)
  ())

(method template-nodes ([template unquote-template])
  (list (get template :form)))

(method template-nodes ([template splice-template])
  (list (get template :form)))

(method template-nodes ([template ordered-template])
  (chain (map 'template-nodes (get template :parts))))

(method template-nodes ([template table-template])
  (chain (map 'template-nodes (get template :values))))

(method template-nodes ([template marker-template])
  (template-nodes (get template :template)))
