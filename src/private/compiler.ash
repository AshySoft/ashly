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

(record code-object code constants nested)

(const quiet-ops
       #{:constant :argument :get-slot :set-slot :uncatch :enter-region :defer :thrown :caught})

(const plain-ops #{:defer :enter-region :leave-region :uncatch :set-slot})

(fn machine-code (analysis machine)
  (code-of (ssa-form analysis) machine))

(fn code-of (function machine)
  (encoded-form (allocated-form (lowered-form (counted-form function) machine) x86-64) machine))

(fn counted-form (function)
  (let ((function (split-edges function))
        (blocks (get function :blocks))
        (entered (entry-states blocks))
        (live (live-ins blocks entered))
        (plain (plain-values blocks))
        (placed (map (fn (block) (placed-counts block blocks entered live plain)) blocks))
        (starts (reduce (fn (starts (_ edges)) (with starts edges)) placed {})))
    (put function
         :blocks
         (collect (map (fn ((block (instructions _)))
                         (let ((number (get block :number)))
                           (put block
                                :instructions
                                (append (if (has-key? starts number) (get starts number) ())
                                        instructions...))))
                       (zip blocks placed))
                  :as (vector :any)))))

(fn split-edges (function)
  (let ((blocks (get function :blocks)))
    (for (from (collect (length blocks)))
      (let ((successors (get blocks from :successors)))
        (if (< (length successors) 2)
            ()
            (for ((index to) (zip (collect (length successors)) successors))
              (if (< (length (get blocks to :predecessors)) 2)
                  ()
                  (let ((between (length blocks))
                        (leading (map (fn (predecessor)
                                        (if (= predecessor from) between predecessor))
                                      (get blocks to :predecessors))))
                    (set blocks (append (put (put blocks
                                                  from
                                                  :successors
                                                  (put-nth (get blocks from :successors)
                                                           index
                                                           between))
                                             to
                                             :predecessors
                                             leading)
                                        (basic-block :number between
                                                     :predecessors (list from)
                                                     :phis ()
                                                     :instructions ()
                                                     :exit (instruction :number false
                                                                        :op :jump
                                                                        :operands ()
                                                                        :data false
                                                                        :at false)
                                                     :successors (list to))))))))))
    (put function :blocks blocks)))

(fn protecting? (block)
  (has? '(:try :catch) (get block :exit :op)))

(fn entry-states (blocks)
  (let ((entered (put (fill :any (length blocks) :with false) 0 '(() ())))
        (waiting '(0)))
    (until (empty? waiting)
      (let ((block (nth blocks (first waiting)))
            (state (state-after (get block :instructions) (nth entered (first waiting))))
            (successors (get block :successors))
            (states (if (protecting? block)
                        (let (((landings regions) state))
                          (list (list (cons (nth successors 1) landings) regions) state))
                        (map (always state) successors))))
        (set waiting (rest waiting))
        (for ((successor state) (zip successors states))
          (if (nth entered successor)
              ()
              (set entered (put entered successor state)
                   waiting (cons successor waiting))))))
    entered))

(fn stepped ((landings regions) instruction)
  (let ((op (get instruction :op)))
    (if (= op :uncatch)
        (list (rest landings) regions)
        (= op :enter-region)
        (list landings (cons (get instruction :number) regions))
        (= op :leave-region)
        (list landings (rest regions))
        (list landings regions))))

(fn states-through (instructions state)
  (map (fn (instruction)
         (let ((before state))
           (set state (stepped state instruction))
           before))
       instructions))

(fn state-after (instructions state)
  (reduce 'stepped instructions state))

(fn landed ((landings _) live)
  (reduce (fn (all landing) (union all (nth live landing))) landings #{}))

(fn numbers-of (instructions)
  (set-of (map (fn (instruction) (get instruction :number)) instructions)...))

(fn outgoing (block blocks live)
  (reduce (fn (all successor)
            (union all (difference (nth live successor) (numbers-of (get blocks successor :phis)))))
          (get block :successors)
          #{}))

(fn phi-uses (block blocks)
  (let ((successors (get block :successors)))
    (if (= (length successors) 1)
        (let ((successor (nth blocks (first successors)))
              (at (position (is (get block :number)) (get successor :predecessors))))
          (map (fn (phi) (nth (get phi :operands) at)) (get successor :phis)))
        ())))

(fn failing-exit? (exit)
  (has? '(:throw :switch) (get exit :op)))

(fn live-ins (blocks entered)
  (let ((live (fill :any (length blocks) :with #{}))
        (changed true))
    (while changed
      (set changed false)
      (for (block (reverse (collect blocks)))
        (let ((number (get block :number))
              (now (block-live block blocks live (nth entered number))))
          (if (= now (nth live number))
              ()
              (set live (put live number now)
                   changed true)))))
    live))

(fn block-live (block blocks live state)
  (let ((instructions (get block :instructions))
        (exit (get block :exit))
        (owned (union (outgoing block blocks live)
                      (set-of (phi-uses block blocks)...)
                      (set-of (get exit :operands)...)
                      (if (failing-exit? exit)
                          (landed (state-after instructions state) live)
                          #{}))))
    (for ((instruction before) (reverse (zip instructions (states-through instructions state))))
      (if (has? quiet-ops (get instruction :op))
          ()
          (set owned (union owned (landed before live))))
      (set owned (union (without owned (get instruction :number))
                        (set-of (get instruction :operands)...))))
    (difference owned (numbers-of (get block :phis)))))

(fn plain-values (blocks)
  (let ((plain #{}))
    (for (block blocks)
      (for (instruction (get block :instructions))
        (let ((op (get instruction :op)))
          (if (or (has? plain-ops op)
                  (and (= op :constant) (plain-constant? (get instruction :data))))
              (set plain (append plain (get instruction :number)))
              ()))))
    plain))

(fn word? (value)
  (and (int? value) (<= -9223372036854775808 value 9223372036854775807)))

(fn plain-constant? (value)
  (or (boolean? value) (= value ()) (float? value) (word? value)))

(fn counting (op value plain)
  (if (has? plain value)
      ()
      (list (instruction :number false :op op :operands (list value) :data false :at false))))

(fn placed-counts (block blocks entered live plain)
  (let ((instructions (get block :instructions))
        (exit (get block :exit))
        (op (get exit :op))
        (state (nth entered (get block :number)))
        (successors (get block :successors))
        (borrowed (if (has? '(:branch :try) op) (get exit :operands) ()))
        (consumed (if (has? '(:branch :try) op) () (get exit :operands)))
        (flow (union (outgoing block blocks live)
                     (set-of borrowed...)
                     (if (failing-exit? exit) (landed (state-after instructions state) live) #{})))
        (owned flow)
        (after ()))
    (for (value (reverse (append (phi-uses block blocks) consumed...)))
      (if (has? owned value)
          (set after (append (counting :retain value plain) after...))
          (set owned (append owned value))))
    (for ((instruction before) (reverse (zip instructions (states-through instructions state))))
      (let ((number (get instruction :number))
            (implied (if (has? quiet-ops (get instruction :op)) #{} (landed before live)))
            (released (chain (map (fn (value) (counting :release value plain))
                                  (difference implied owned))))
            (retained ()))
        (set owned (union owned implied))
        (if (or (= number false) (has? owned number))
            ()
            (set released (append (counting :release number plain) released...)))
        (set owned (without owned number))
        (for (value (reverse (get instruction :operands)))
          (if (has? owned value)
              (set retained (append (counting :retain value plain) retained...))
              (set owned (append owned value))))
        (set after (append retained instruction released... after...))))
    (let ((unused (chain (map (fn (phi)
                                (if (has? owned (get phi :number))
                                    ()
                                    (counting :release (get phi :number) plain)))
                              (get block :phis))))
          (landing (if (protecting? block) (nth successors 1) false)))
      (list (append unused after...)
            (if (< (length successors) 2)
                {}
                (reduce (fn (edges successor)
                          (if (= successor landing)
                              edges
                              (put edges
                                   successor
                                   (chain (map (fn (value) (counting :release value plain))
                                               (difference flow (nth live successor)))))))
                        successors
                        {}))))))

(record lowered-function shape blocks next constants nested frame)

(record machine-block number instructions exit)

(record lowering
  machine
  shape
  entered
  landings
  used
  next
  emitted
  constants
  nested
  frame
  slots
  resolved
  value)

(const argument-registers '((:rdi :rsi) (:rdx :rcx) (:r8 :r9)))

(const rust-registers '((:rsi :rdx) (:rcx :r8)))

(fn lowered-form (function machine)
  (let ((blocks (get function :blocks))
        (protecting (filter 'protecting? blocks))
        (lambda (get function :lambda))
        (parameters (and lambda (get lambda :parameters)))
        (shape {:required (if parameters (length (get parameters :required)) 0)
                :more (and parameters
                           (or (get parameters :rest) (not (empty? (get parameters :keys)))))})
        (state (reduce 'slotted
                       (chain (map (fn (block) (get block :instructions)) blocks))
                       (lowering :machine machine
                                 :shape shape
                                 :entered (entry-states blocks)
                                 :landings (set-of (map (fn (block) (nth (get block :successors) 1))
                                                        protecting)...)
                                 :used (used-values blocks)
                                 :next (* 2 (+ (highest-value blocks) 1))
                                 :emitted ()
                                 :constants ()
                                 :nested ()
                                 :frame (if (get shape :more) 16 0)
                                 :slots (if (get shape :more) {:count -16} {})
                                 :resolved false
                                 :value false)))
        (state (reduce (fn (state block)
                         (slot-reserved state
                                        (slot-key :record (get block :number))
                                        (record-size state)))
                       protecting
                       state))
        (state (if (any? (fn (block)
                           (any? (fn (instruction)
                                   (has? '(:captured :own-group) (get instruction :op)))
                                 (get block :instructions)))
                         blocks)
                   (slot-reserved state :self 16)
                   state))
        (made ()))
    (for (block blocks)
      (set state (block-lowered (put state :emitted ()) block blocks)
           made (cons (machine-block :number (get block :number)
                                     :instructions (reverse (get state :emitted))
                                     :exit (get state :value))
                      made)))
    (lowered-function :shape (put shape :slots (get state :slots))
                      :blocks (collect (reverse made) :as (vector :any))
                      :next (get state :next)
                      :constants (get state :constants)
                      :nested (get state :nested)
                      :frame (get state :frame))))

(fn highest-value (blocks)
  (reduce (fn (highest block)
            (reduce (fn (highest instruction)
                      (let ((number (get instruction :number)))
                        (if (and number (> number highest)) number highest)))
                    (append (get block :phis) (get block :instructions)...)
                    highest))
          blocks
          -1))

(fn used-values (blocks)
  (let ((used #{}))
    (for (block blocks)
      (for (instruction (append (get block :phis) (get block :instructions)... (get block :exit)))
        (set used (append used (get instruction :operands)...))))
    used))

(fn slot-reserved (state key bytes)
  (let ((frame (+ (get state :frame) bytes)))
    (with state {:frame frame :slots (put (get state :slots) key (- frame))})))

(fn slotted (state instruction)
  (let ((op (get instruction :op))
        (key (if (has? '(:get-slot :set-slot) op)
                 (slot-key :local (get instruction :data :number))
                 (= op :enter-region)
                 (slot-key :region (get instruction :number))
                 false)))
    (if (and key (not (has-key? (get state :slots) key)))
        (slot-reserved state key 16)
        state)))

(fn record-size (state)
  (* 16 (div (+ (offset-of state :record) 15) 16)))

(fn kind-of (state kind)
  (get state :machine :kinds kind))

(fn offset-of (state name)
  (get state :machine :offsets name))

(fn slot-key (kind number)
  (string kind " " number))

(fn local-slot? (key)
  (and (string? key) (starts-with? key "local ")))

(fn slot-of (state key)
  (get state :slots key))

(fn tag-of (value)
  (* 2 value))

(fn payload-of (value)
  (+ (* 2 value) 1))

(fn pair-of (value)
  (list (tag-of value) (payload-of value)))

(fn imm (n)
  (list :imm n))

(fn at (base offset)
  (list :mem base offset))

(fn immediate (state kind n)
  (list (imm (kind-of state kind)) (imm n)))

(fn lowered (state instructions)
  (put state :emitted (append (reverse instructions) (get state :emitted)...)))

(fn fresh-registers (state count)
  (let ((next (get state :next)))
    (with state {:next (+ next count) :value (map (fn (n) (+ next n)) count)})))

(fn moved ((tag payload) (into-tag into-payload))
  (list (list :mov into-tag tag) (list :mov into-payload payload)))

(fn defined (state number pair)
  (lowered state (moved pair (pair-of number))))

(fn emptied (state number)
  (if (has? (get state :used) number)
      (defined state number (immediate state :empty 0))
      state))

(fn tabled (state entry)
  (let ((constants (get state :constants)))
    (with state {:constants (append constants entry) :value (length constants)})))

(fn loaded (state entry retained)
  (let ((state (tabled state entry))
        (index (get state :value))
        (state (fresh-registers state 2))
        (pair (get state :value))
        (state (lowered state
                        (moved (list (list :constant index 0) (list :constant index 8)) pair))))
    (put (if retained (lowered state (list (cons :retain pair))) state) :value pair)))

(fn callee-reads (instructions unbound)
  (let ((reads {})
        (start 0))
    (for ((instruction index) (zip instructions (collect (length instructions))))
      (let ((op (get instruction :op))
            (callee (if (= op :call) (get instruction :data :callee) false)))
        (if (= op :retain)
            ()
            (begin
              (if (and callee
                       (if (= (type callee) 'global-callee)
                           (has? unbound (get callee :name))
                           (and (= (type callee) 'builtin-callee)
                                (ashly-callee? (get instruction :data)))))
                  (set reads (put reads start instruction))
                  ())
              (set start (+ index 1))))))
    reads))

(fn callee-read (state instruction)
  (let ((callee (get instruction :data :callee))
        (state (fresh-registers state 2))
        (pair (get state :value)))
    (put (if (= (type callee) 'global-callee)
             (let ((state (tabled state (list :binding (get callee :name)))))
               (lowered state
                        (list (list :binding (get state :value))
                              (list :mov (nth pair 1) :rax)
                              (list :mov (first pair) (imm (kind-of state :function)))
                              (cons :retain pair))))
             (let ((value (pair-of (first (get instruction :operands)))))
               (rust-called (lowered state (list (cons :retain value)))
                            :callable
                            (list value)
                            pair)))
         :resolved
         pair)))

(fn global-function (state name)
  (if (get state :resolved)
      (with state {:value (get state :resolved) :resolved false})
      (loaded state (list :global name) true)))

(fn literal (state value)
  (if (word? value)
      (put state :value (immediate state :integer value))
      (boolean? value)
      (put state :value (immediate state (if value :true :false) 0))
      (= value ())
      (put state :value (immediate state :empty 0))
      (loaded state (list :value value) (not (float? value)))))

(fn literals (state values)
  (gathered state values 'literal))

(fn rust-function (state name)
  (let ((functions (get state :machine :functions)))
    (if (has-key? functions name)
        (get functions name)
        (error (string name " has no place in Rust's table")))))

(fn rust-called (state name values into)
  (let (((place count) (rust-function state name)))
    (if (= count false)
        (any-called state place values into)
        (= count (length values))
        (fixed-called state place values into)
        (let ((state (loaded state (list :value name) true)))
          (rust-called state :wrong-builtin-count (cons (get state :value) values) into)))))

(fn stack-stores (values base)
  (chain (map (fn ((index pair))
                (moved pair
                       (list (at :rsp (+ base (* 16 index))) (at :rsp (+ base (* 16 index) 8)))))
              (zip (collect (length values)) values))))

(fn register-moves (values registers)
  (chain (map (fn ((pair registers)) (moved pair registers)) (zip values registers))))

(fn fixed-called (state place values into)
  (let ((stacked (drop values 2))
        (bytes (* 16 (length stacked)))
        (passed (take values 2))
        (registers (take rust-registers (length passed))))
    (lowered state
             (append (if (empty? stacked) () (list (list :stack (- bytes))))
                     (stack-stores stacked 0)...
                     (register-moves passed registers)...
                     (list :mov :rdi :r15)
                     (list :call-rust place (cons :rdi (chain registers)))
                     (if (empty? stacked) () (list (list :stack bytes)))...
                     (moved '(:rax :rdx) into)...))))

(fn any-called (state place values into)
  (let ((rest (drop values 2))
        (bytes (+ 16 (* 16 (length rest))))
        (gone (immediate state :gone 0))
        (passed (take (append values gone gone) 2)))
    (lowered state
             (append (list (list :stack (- bytes)) (list :mov (at :rsp 0) (imm (length rest))))
                     (stack-stores rest 16)...
                     (register-moves passed rust-registers)...
                     (list :lea :r9 (at :rsp 16))
                     (list :mov :rdi :r15)
                     (list :call-rust place '(:rdi :rsi :rdx :rcx :r8 :r9))
                     (list :stack bytes)
                     (moved '(:rax :rdx) into)...))))

(fn ashly-call-setup (function values)
  (let ((stacked (drop values 3))
        (passed (take values 3))
        (registers (take argument-registers (length passed))))
    (list (append (if (empty? stacked) () (list (list :stack (- (* 16 (length stacked))))))
                  (stack-stores stacked 0)...
                  (register-moves passed registers)...
                  (list :mov :rax function)
                  (list :mov :r10 (imm (length values))))
          (append '(:rax :r10) (chain registers)...))))

(fn ashly-called (state function values into)
  (let (((setup uses) (ashly-call-setup function values)))
    (lowered state (append setup (list :call-ashly uses) (moved '(:rax :rdx) into)...))))

(fn operation (state instruction name data)
  (let ((state (literals state data)))
    (rust-called state
                 name
                 (append (map 'pair-of (get instruction :operands)) (get state :value)...)
                 (pair-of (get instruction :number)))))

(fn leading (state instruction name data)
  (let ((state (literals state data)))
    (rust-called state
                 name
                 (append (get state :value) (map 'pair-of (get instruction :operands))...)
                 (pair-of (get instruction :number)))))

(fn key-plan (key)
  (let ((parts (get key :parts)))
    (list (get key :keyword)
          (and parts (get parts :item))
          (and parts (get parts :names))
          (and parts (get parts :defaulted)))))

(fn slot-loaded (state key retained)
  (let ((offset (slot-of state key))
        (state (fresh-registers state 2))
        (pair (get state :value))
        (state (lowered state (moved (list (at :rbp offset) (at :rbp (+ offset 8))) pair))))
    (put (if retained (lowered state (list (cons :retain pair))) state) :value pair)))

(fn self-called (state instruction name data)
  (let ((state (slot-loaded state :self true))
        (self (get state :value))
        (state (literals state data)))
    (rust-called state name (cons self (get state :value)) (pair-of (get instruction :number)))))

(fn nested-entry (state function)
  (let ((nested (get state :nested)))
    (with state
          {:nested (append nested (code-of function (get state :machine)))
           :value (length nested)})))

(fn data-operation (name)
  (fn (state instruction) (operation state instruction name (list (get instruction :data)))))

(fn bare-operation (name)
  (fn (state instruction) (operation state instruction name ())))

(const lowerings
       {:constant (fn (state instruction)
                    (let ((state (literal state (get instruction :data))))
                      (defined state (get instruction :number) (get state :value))))
        :argument 'argument-lowered
        :rest-arguments (fn (state instruction) (rest-lowered state instruction :rest-arguments))
        :argument-keywords (fn (state instruction)
                             (rest-lowered state instruction :argument-keywords))
        :element (data-operation :element)
        :elements (data-operation :elements)
        :element-keywords (data-operation :element-keywords)
        :match (data-operation :match)
        :match-table (data-operation :match-table)
        :entry (data-operation :entry)
        :check-keywords (fn (state instruction)
                          (let ((data (get instruction :data)))
                            (operation state
                                       instruction
                                       :check-keywords
                                       (list (list (map (fn (key) (get key :keyword))
                                                        (get data :keys))
                                                   (get data :called))))))
        :passed? (data-operation :passed?)
        :passed (data-operation :passed)
        :whole (fn (state instruction)
                 (operation state instruction :whole (list (key-plan (get instruction :data)))))
        :fill (fn (state instruction)
                (operation state instruction :fill (list (key-plan (get instruction :data)))))
        :check (fn (state instruction)
                 (let ((data (get instruction :data)))
                   (operation state
                              instruction
                              :check
                              (list (list (get data :local :name)
                                          (get data :local :type)
                                          (get data :called))))))
        :check-result (data-operation :check-result)
        :captured (fn (state instruction)
                    (self-called state instruction :captured (list (get instruction :data))))
        :own-group (fn (state instruction) (self-called state instruction :own-group ()))
        :make-cell (bare-operation :make-cell)
        :get-cell (bare-operation :get-cell)
        :set-cell (bare-operation :set-cell)
        :get-slot (fn (state instruction)
                    (let ((state (slot-loaded state
                                              (slot-key :local (get instruction :data :number))
                                              true)))
                      (defined state (get instruction :number) (get state :value))))
        :set-slot 'slot-set
        :closure (fn (state instruction)
                   (let ((state (nested-entry state (get instruction :data)))
                         (state (loaded state (list :code (get state :value)) true)))
                     (rust-called state
                                  :closure
                                  (cons (get state :value)
                                        (map 'pair-of (get instruction :operands)))
                                  (pair-of (get instruction :number)))))
        :group (fn (state instruction)
                 (let ((state (gathered state (get instruction :data) 'nested-entry))
                       (state (loaded state (list :codes (get state :value)) true)))
                   (rust-called state
                                :group
                                (cons (get state :value) (map 'pair-of (get instruction :operands)))
                                (pair-of (get instruction :number)))))
        :member (data-operation :member)
        :call (fn (state instruction) (call-lowered state instruction false))
        :make (fn (state instruction)
                (let ((data (get instruction :data)))
                  (leading state
                           instruction
                           :make
                           (list (list (get data :name) (get data :keywords))))))
        :build (fn (state instruction)
                 (leading state instruction :build (list (get instruction :data))))
        :markers (data-operation :markers)
        :record (fn (state instruction)
                  (leading state instruction :record (list (get instruction :data))))
        :missing (data-operation :missing)
        :path (data-operation :path)
        :define-fn (data-operation :define-fn)
        :define-macro (data-operation :define-macro)
        :define-method (data-operation :define-method)
        :define-const (data-operation :define-const)
        :defer 'deferred
        :enter-region 'region-entered
        :leave-region 'region-left
        :uncatch 'uncaught
        :unstick (data-operation :unstick)
        :reach (data-operation :reach)
        :stick (bare-operation :stick)
        :tag (fn (state instruction)
               (operation state instruction :tag (list (get instruction :data :name))))
        :thrown (fn (state instruction) (defined state (get instruction :number) '(:rax :rdx)))
        :caught (fn (state instruction)
                  (defined state
                           (get instruction :number)
                           (if (= (get instruction :data) :error) '(:rax :rdx) '(:rdi :rsi))))
        :walk (bare-operation :walk)
        :next (bare-operation :next)
        :item (bare-operation :item)
        :retain (fn (state instruction)
                  (lowered state
                           (list (cons :retain (pair-of (first (get instruction :operands)))))))
        :release (fn (state instruction)
                   (lowered state
                            (list (cons :release (pair-of (first (get instruction :operands)))))))})

(fn argument-lowered (state instruction)
  (let ((index (get instruction :data))
        (number (get instruction :number)))
    (defined state
             number
             (if (get state :shape :more)
                 (list (at :rbp (+ 16 (* 16 index))) (at :rbp (+ 24 (* 16 index))))
                 (< index 3)
                 (nth argument-registers index)
                 (list (at :rbp (- (* 16 index) 32)) (at :rbp (- (* 16 index) 24)))))))

(fn rest-lowered (state instruction name)
  (let ((n (get instruction :data))
        ((place _) (get state :machine :functions name))
        (state (fresh-registers state 8))
        ((count first-tag first-payload second-tag second-payload gone rest zero)
         (get state :value)))
    (lowered state
             (append (list (list :mov count (at :rbp (slot-of state :count)))
                           (list :mov first-tag (at :rbp (+ 16 (* 16 n))))
                           (list :mov first-payload (at :rbp (+ 24 (* 16 n))))
                           (list :mov second-tag (at :rbp (+ 32 (* 16 n))))
                           (list :mov second-payload (at :rbp (+ 40 (* 16 n))))
                           (list :mov gone (imm (kind-of state :gone)))
                           (list :cmp count (imm (+ n 1)))
                           (list :cmov :l first-tag gone)
                           (list :cmp count (imm (+ n 2)))
                           (list :cmov :l second-tag gone)
                           (list :mov rest count)
                           (list :sub rest (imm (+ n 2)))
                           (list :mov zero (imm 0))
                           (list :cmp rest (imm 0))
                           (list :cmov :l rest zero)
                           (list :stack -16)
                           (list :mov (at :rsp 0) rest))
                     (register-moves (list (list first-tag first-payload)
                                           (list second-tag second-payload))
                                     rust-registers)...
                     (list :lea :r9 (at :rbp (+ 48 (* 16 n))))
                     (list :mov :rdi :r15)
                     (list :call-rust place '(:rdi :rsi :rdx :rcx :r8 :r9))
                     (list :stack 16)
                     (moved '(:rax :rdx) (pair-of (get instruction :number)))...))))

(fn slot-set (state instruction)
  (let ((key (slot-key :local (get instruction :data :number)))
        (offset (slot-of state key))
        (state (slot-loaded state key false))
        (state (lowered state (list (cons :release (get state :value)))))
        (state (lowered state (moved (pair-of (first (get instruction :operands)))
                                     (list (at :rbp offset) (at :rbp (+ offset 8)))))))
    (emptied state (get instruction :number))))

(fn member-function (state callee group)
  (let ((state (fresh-registers state 2))
        (function (get state :value)))
    (put (rust-called state
                      :member
                      (list (pair-of group) (immediate state :integer (get callee :member)))
                      function)
         :value
         function)))

(fn callee-function (state instruction)
  (let ((data (get instruction :data))
        (callee (get data :callee))
        (operands (get instruction :operands))
        (kind (type callee)))
    (if (= kind 'global-callee)
        (let ((state (global-function state (get callee :name))))
          (put state :value (list (get state :value) (map 'pair-of operands))))
        (= kind 'local-callee)
        (let ((state (member-function state callee (first operands))))
          (put state :value (list (get state :value) (map 'pair-of (rest operands)))))
        (let ((state (lowered state (list (cons :release (pair-of (first operands)))))))
          (with state
                {:value (list (get state :resolved) (map 'pair-of (rest operands)))
                 :resolved false})))))

(fn ashly-callee? (data)
  (let ((callee (get data :callee)))
    (and (not (get data :spread))
         (or (not (= (type callee) 'builtin-callee))
             (and (= (get callee :name) 'call) (= (get callee :spreads) false))))))

(fn call-lowered (state instruction tail)
  (let ((data (get instruction :data))
        (callee (get data :callee))
        (into (pair-of (get instruction :number))))
    (if (and (get data :spread) (= (type callee) 'builtin-callee))
        (let ((state (literals state (list (get data :spread)))))
          (rust-called state
                       :spread-builtin
                       (append (list (immediate state
                                                :integer
                                                (first (rust-function state (get callee :name))))
                                     (first (get state :value)))
                               (map 'pair-of (get instruction :operands))...)
                       into))
        (get data :spread)
        (let ((state (if (= (type callee) 'local-callee)
                         (member-function state callee (first (get instruction :operands)))
                         (global-function state (get callee :name))))
              (function (get state :value))
              (state (literals state (list (get data :spread))))
              (arguments (if (= (type callee) 'local-callee)
                             (rest (get instruction :operands))
                             (get instruction :operands))))
          (rust-called state
                       :spread
                       (append (list function (first (get state :value)))
                               (map 'pair-of arguments)...)
                       into))
        (ashly-callee? data)
        (let ((state (callee-function state instruction))
              (((_ function) values) (get state :value)))
          (if tail
              (let (((setup uses) (ashly-call-setup function values)))
                (put (lowered state setup) :value (list :tail uses (max 0 (- (length values) 3)))))
              (ashly-called state function values into)))
        (int? (get callee :spreads))
        (rust-called state
                     :append-all
                     (cons (immediate state :integer (get callee :spreads))
                           (map 'pair-of (get instruction :operands)))
                     into)
        (rust-called state (get callee :name) (map 'pair-of (get instruction :operands)) into))))

(fn record-written (state base offset head kind landing (tag payload))
  (let ((field (fn (name more) (at base (+ offset (offset-of state name) more)))))
    (list (list :mov (call field :previous 0) head)
          (list :mov (call field :kind 0) (imm (get state :machine :records kind)))
          (list :mov (call field :frame 0) :rbp)
          (list :mov (call field :stack 0) :rsp)
          (list :mov (call field :landing 0) landing)
          (list :mov (call field :value 0) tag)
          (list :mov (call field :value 8) payload))))

(fn deferred (state instruction)
  (let ((state (fresh-registers state 1))
        ((head) (get state :value))
        (chain (at :r15 (offset-of state :chain)))
        (pair (pair-of (first (get instruction :operands))))
        (state (lowered state
                        (append (list (list :stack (- (record-size state))) (list :mov head chain))
                                (record-written state :rsp 0 head :defer (imm 0) pair)...
                                (list :mov chain :rsp)))))
    (emptied state (get instruction :number))))

(fn region-entered (state instruction)
  (let ((offset (slot-of state (slot-key :region (get instruction :number))))
        (state (fresh-registers state 1))
        ((head) (get state :value))
        (state (lowered state
                        (list (list :mov head (at :r15 (offset-of state :chain)))
                              (list :mov (at :rbp offset) head)
                              (list :mov (at :rbp (+ offset 8)) :rsp)))))
    (emptied state (get instruction :number))))

(fn region-left (state instruction)
  (let (((_ regions) (get state :value)))
    (emptied (lowered state
                      (list (list :leave-region (slot-of state
                                                         (slot-key :region (first regions))))))
             (get instruction :number))))

(fn uncaught (state instruction)
  (let ((state (fresh-registers state 4))
        ((record previous tag payload) (get state :value))
        (chain (at :r15 (offset-of state :chain)))
        (state (lowered state
                        (list (list :mov record chain)
                              (list :mov previous (at record (offset-of state :previous)))
                              (list :mov chain previous)
                              (list :mov tag (at record (offset-of state :value)))
                              (list :mov payload (at record (+ (offset-of state :value) 8)))
                              (list :release tag payload)))))
    (emptied state (get instruction :number))))

(fn entry-lowered (state)
  (let ((shape (get state :shape))
        (slots (get state :slots))
        (state (lowered state (list '(:enter))))
        (state (if (get shape :more)
                   (lowered state (list (list :mov (at :rbp (slot-of state :count)) :r10)))
                   state))
        (state (if (has-key? slots :self)
                   (lowered state
                            (list (list :mov
                                        (at :rbp (slot-of state :self))
                                        (imm (kind-of state :function)))
                                  (list :mov (at :rbp (+ (slot-of state :self) 8)) :rax)))
                   (let ((state (fresh-registers state 2))
                         ((tag payload) (get state :value)))
                     (lowered state
                              (list (list :mov tag (imm (kind-of state :function)))
                                    (list :mov payload :rax)
                                    (list :release tag payload)))))))
    (lowered state
             (map (fn ((key offset)) (list :mov (at :rbp offset) (imm (kind-of state :empty))))
                  (filter (fn ((key _)) (local-slot? key)) (pairs slots))))))

(fn frame-released (state)
  (reduce (fn (state (key _))
            (if (or (= key :self) (local-slot? key))
                (let ((state (slot-loaded state key false)))
                  (lowered state (list (cons :release (get state :value)))))
                state))
          (pairs (get state :slots))
          state))

(fn phi-copies (state block blocks)
  (let ((successors (get block :successors))
        (successor (and (= (length successors) 1) (nth blocks (first successors))))
        (phis (if successor (get successor :phis) ()))
        (at (and successor (position (is (get block :number)) (get successor :predecessors))))
        (state (fresh-registers state (* 2 (length phis))))
        (temporaries (partition (get state :value) 2)))
    (lowered state
             (append (chain (map (fn ((phi pair))
                                   (moved (pair-of (nth (get phi :operands) at)) pair))
                                 (zip phis temporaries)))
                     (chain (map (fn ((phi pair)) (moved pair (pair-of (get phi :number))))
                                 (zip phis temporaries)))...))))

(fn block-lowered (state block blocks)
  (let ((number (get block :number))
        (instructions (get block :instructions))
        (exit (get block :exit))
        (op (get exit :op))
        (last (if (empty? instructions) false (first (reverse instructions))))
        (tail (and last
                   (= op :return)
                   (= (get exit :operands) (list (get last :number)))
                   (= (get last :op) :call)
                   (get last :data :tail)
                   (ashly-callee? (get last :data))))
        (state (if (= number 0) (entry-lowered state) state))
        (state (if (has? (get state :landings) number) (lowered state (list '(:landing))) state))
        (states (states-through instructions (nth (get state :entered) number)))
        (reads (callee-reads instructions (get state :machine :unbound)))
        (state (reduce (fn (state (instruction before index))
                         (let ((state (if (has-key? reads index)
                                          (callee-read state (get reads index))
                                          state)))
                           (if (and tail (= instruction last))
                               (frame-released state)
                               (call (get lowerings (get instruction :op))
                                     (put state :value before)
                                     instruction))))
                       (zip instructions states (collect (length instructions)))
                       state)))
    (if tail
        (call-lowered state last true)
        (exit-lowered state block blocks))))

(fn exit-lowered (state block blocks)
  (let ((exit (get block :exit))
        (op (get exit :op))
        (operands (get exit :operands))
        (successors (get block :successors)))
    (if (= op :jump)
        (put (phi-copies state block blocks) :value (list :jump (first successors)))
        (= op :branch)
        (put state
             :value
             (list :branch (tag-of (first operands)) (first successors) (nth successors 1)))
        (= op :switch)
        (let ((state (literals state (list (get exit :data))))
              (clauses (first (get state :value)))
              (state (fresh-registers state 2))
              (index (get state :value))
              (state (rust-called state :case (list (pair-of (first operands)) clauses) index)))
          (put state :value (list :switch (nth index 1) successors)))
        (= op :return)
        (let ((state (frame-released state)))
          (put (lowered state (moved (pair-of (first operands)) '(:rax :rdx))) :value '(:return)))
        (= op :throw)
        (let ((state (fresh-registers state 2))
              (state (rust-called state :throw (map 'pair-of operands) (get state :value))))
          (put state :value '(:trap)))
        (let ((record (slot-of state (slot-key :record (get block :number))))
              (state (fresh-registers state 3))
              ((head address base) (get state :value))
              (chain (at :r15 (offset-of state :chain)))
              (catching (= op :catch))
              (pair (if catching (pair-of (first operands)) (immediate state :empty 0))))
          (put (lowered state
                        (append (list (list :mov head chain)
                                      (list :lea address (list :label (nth successors 1))))
                                (record-written state
                                                :rbp
                                                record
                                                head
                                                (if catching :block :try)
                                                address
                                                pair)...
                                (list :lea base (at :rbp record))
                                (list :mov chain base)))
               :value
               (list :protect (first successors) (nth successors 1)))))))

(record allocated-function shape blocks constants nested frame assignment origins)

(record register-file allocatable clobbering entered returned frame)

(const x86-64
       (register-file :allocatable '(:rax :rcx :rdx :rbx :rsi :rdi :r8 :r9 :r10 :r12 :r13 :r14)
                      :clobbering #{:call-rust :call-ashly :landing :leave-region :binding}
                      :entered (append '(:rax :r10) (chain argument-registers)...)
                      :returned '(:rax :rdx)
                      :frame :rbp))

(fn allocated-form (lowered file)
  (let ((registers (get file :allocatable))
        (blocks (get lowered :blocks))
        (frame (get lowered :frame))
        (next (get lowered :next))
        (origins {})
        (slots {})
        (spills #{})
        (assignment false))
    (until assignment
      (let ((live (machine-live blocks file))
            (fresh-spills (if (empty? spills) (crossing blocks live file) spills)))
        (for (spilled (difference fresh-spills (set-of (keys slots)...)))
          (set frame (+ frame 8)
               slots (put slots spilled (- frame))))
        (let (((rewritten after named)
               (spill-rewritten blocks fresh-spills slots next origins file)))
          (set blocks rewritten
               next after
               origins named
               spills #{})
          (let ((live (machine-live blocks file))
                ((graph affinity vregs) (interference blocks live file))
                ((colors failed) (colored vregs graph affinity registers)))
            (if (empty? failed)
                (set assignment colors)
                (set spills (set-of (map (fn (vreg) (victim vreg graph origins)) failed)...)))))))
    (allocated-function :shape (get lowered :shape)
                        :blocks blocks
                        :constants (get lowered :constants)
                        :nested (get lowered :nested)
                        :frame (* 16 (div (+ frame 15) 16))
                        :assignment assignment
                        :origins origins)))

(fn victim (vreg graph origins)
  (if (has-key? origins vreg)
      (let ((others (filter (fn (other) (and (int? other) (not (has-key? origins other))))
                            (collect (get graph vreg)))))
        (if (empty? others)
            (error (format "no register is left for v%d" vreg))
            (first (sort others :by (fn (other) (- (length (get graph other))))))))
      vreg))

(fn operand-registers (operand)
  (if (or (int? operand) (keyword? operand))
      (list operand)
      (and (list? operand) (= (first operand) :mem))
      (filter (fn (part) (or (int? part) (keyword? part)))
              (list (nth operand 1) (if (> (length operand) 3) (nth operand 3) false)))
      ()))

(fn effects (instruction file)
  (let ((op (first instruction))
        (registers (get file :allocatable))
        ((defined used)
         (if (= op :mov)
             (let (((_ into from) instruction))
               (if (or (int? into) (keyword? into))
                   (list (list into) (operand-registers from))
                   (list () (append (operand-registers into) (operand-registers from)...))))
             (= op :lea)
             (list (list (nth instruction 1)) (operand-registers (nth instruction 2)))
             (= op :cmp)
             (list ()
                   (append (operand-registers (nth instruction 1))
                           (operand-registers (nth instruction 2))...))
             (= op :cmov)
             (list (list (nth instruction 2))
                   (cons (nth instruction 2) (operand-registers (nth instruction 3))))
             (= op :sub)
             (list (list (nth instruction 1))
                   (cons (nth instruction 1) (operand-registers (nth instruction 2))))
             (has? '(:call-rust :call-ashly) op)
             (list registers (first (reverse instruction)))
             (has? '(:retain :release) op)
             (list () (rest instruction))
             (= op :enter)
             (list (get file :entered) ())
             (has? '(:landing :leave-region :binding) op)
             (list registers ())
             (list () ()))))
    (list (tracked defined registers) (tracked used registers))))

(fn tracked (named registers)
  (filter (fn (register) (or (int? register) (has? registers register))) named))

(fn exit-uses (exit file)
  (let ((op (first exit)))
    (tracked (if (has? '(:branch :switch) op)
                 (list (nth exit 1))
                 (= op :return)
                 (get file :returned)
                 (= op :tail)
                 (nth exit 1)
                 ())
             (get file :allocatable))))

(fn exit-successors (exit)
  (let ((op (first exit)))
    (if (= op :jump)
        (list (nth exit 1))
        (= op :branch)
        (list (nth exit 2) (nth exit 3))
        (= op :switch)
        (nth exit 2)
        (= op :protect)
        (list (nth exit 1) (nth exit 2))
        ())))

(fn live-out (block live)
  (reduce (fn (all successor) (union all (nth live successor)))
          (exit-successors (get block :exit))
          #{}))

(fn machine-live (blocks file)
  (let ((live (fill :any (length blocks) :with #{}))
        (changed true))
    (while changed
      (set changed false)
      (for (block (reverse (collect blocks)))
        (let ((now (union (live-out block live)
                          (set-of (exit-uses (get block :exit) file)...))))
          (for (instruction (reverse (get block :instructions)))
            (let (((defined used) (effects instruction file)))
              (set now (union (difference now (set-of defined...)) (set-of used...)))))
          (if (= now (nth live (get block :number)))
              ()
              (set live (put live (get block :number) now)
                   changed true)))))
    live))

(fn crossing (blocks live file)
  (let ((crossed #{}))
    (for (block blocks)
      (let ((now (union (live-out block live) (set-of (exit-uses (get block :exit) file)...))))
        (for (instruction (reverse (get block :instructions)))
          (let (((defined used) (effects instruction file)))
            (if (has? (get file :clobbering) (first instruction))
                (set crossed (union crossed
                                    (set-of (filter 'int?
                                                    (difference now (set-of defined...)))...)))
                ())
            (set now (union (difference now (set-of defined...)) (set-of used...)))))))
    crossed))

(fn spill-rewritten (blocks spills slots next origins file)
  (let ((origin (fn (vreg) (if (has-key? origins vreg) (get origins vreg) vreg)))
        (rewrite (fn (instruction (defined used))
                   (let ((touched (filter (fn (vreg) (has? spills vreg))
                                          (distinct (append defined used...))))
                         (names (table (chain (map (fn (vreg)
                                                     (set next (+ next 1))
                                                     (list vreg (- next 1)))
                                                   touched))...)))
                     (for (vreg touched)
                       (set origins (put origins (get names vreg) (call origin vreg))))
                     (append (map (fn (vreg)
                                    (list :mov
                                          (get names vreg)
                                          (list :mem
                                                (get file :frame)
                                                (get slots (call origin vreg)))))
                                  (filter (fn (vreg) (has? used vreg)) touched))
                             (instruction-renamed instruction names)
                             (map (fn (vreg)
                                    (list :mov
                                          (list :mem
                                                (get file :frame)
                                                (get slots (call origin vreg)))
                                          (get names vreg)))
                                  (filter (fn (vreg) (has? defined vreg)) touched))...))))
        (rewritten (map (fn (block)
                          (let ((instructions (chain (map (fn (instruction)
                                                            (call rewrite
                                                                  instruction
                                                                  (effects instruction file)))
                                                          (get block :instructions))))
                                (exit (get block :exit))
                                (loads (call rewrite exit (list () (exit-uses exit file)))))
                            (with block
                                  {:instructions (append instructions
                                                         (take loads (- (length loads) 1))...)
                                   :exit (first (reverse loads))})))
                        blocks)))
    (list (collect rewritten :as (vector :any)) next origins)))

(fn interference (blocks live file)
  (let ((graph {})
        (affinity {})
        (vregs #{})
        (link (fn (from to)
                (if (int? from)
                    (set graph (put graph
                                    from
                                    (append (if (has-key? graph from) (get graph from) #{}) to)))
                    ()))))
    (for (block blocks)
      (let ((now (union (live-out block live) (set-of (exit-uses (get block :exit) file)...))))
        (set vregs (union vregs (set-of (filter 'int? (exit-uses (get block :exit) file))...)))
        (for (instruction (reverse (get block :instructions)))
          (let (((defined used) (effects instruction file))
                (copied (and (= (first instruction) :mov)
                             (= (length defined) 1)
                             (= (length used) 1)
                             (or (int? (nth instruction 2)) (keyword? (nth instruction 2)))
                             (first used)))
                (against (if copied (without now copied) now)))
            (if copied
                (for ((from to) (list (list (first defined) copied) (list copied (first defined))))
                  (if (int? from)
                      (set affinity (put affinity
                                         from
                                         (cons to
                                               (if (has-key? affinity from)
                                                   (get affinity from)
                                                   ()))))
                      ()))
                ())
            (for (register defined)
              (for (other against)
                (if (= register other)
                    ()
                    (begin
                      (call link register other)
                      (call link other register)))))
            (set vregs (union vregs (set-of (filter 'int? (append defined used...))...))
                 now (union (difference now (set-of defined...)) (set-of used...)))))))
    (list graph affinity (sort (collect vregs)))))

(fn colored (vregs graph affinity registers)
  (let ((colors {})
        (failed ()))
    (for (vreg vregs)
      (let ((color-of (fn (other)
                        (if (keyword? other)
                            other
                            (if (has-key? colors other) (get colors other) false))))
            (taken (set-of (filter 'identity
                                   (map color-of
                                        (if (has-key? graph vreg) (get graph vreg) #{})))...))
            (free (fn (color) (and color (not (has? taken color)))))
            (preferred (filter free
                               (map color-of (if (has-key? affinity vreg) (get affinity vreg) ()))))
            (choice (if (empty? preferred) (find free registers) (first preferred))))
        (if choice
            (set colors (put colors vreg choice))
            (set failed (cons vreg failed)))))
    (list colors failed)))

(const register-numbers
       {:rax 0
        :rcx 1
        :rdx 2
        :rbx 3
        :rsp 4
        :rbp 5
        :rsi 6
        :rdi 7
        :r8 8
        :r9 9
        :r10 10
        :r11 11
        :r12 12
        :r13 13
        :r14 14
        :r15 15})

(const conditions {:ae 3 :e 4 :ne 5 :l 12})

(const saved '(:rax :rcx :rdx :rsi :rdi :r8 :r9 :r10))

(fn instruction-renamed (instruction names)
  (let ((op (first instruction))
        (operand (fn (operand) (operand-renamed operand names))))
    (if (has? '(:mov :lea :cmp :sub :retain :release) op)
        (cons op (map operand (rest instruction)))
        (= op :cmov)
        (list op
              (nth instruction 1)
              (call operand (nth instruction 2))
              (call operand (nth instruction 3)))
        (has? '(:branch :switch) op)
        (put-nth instruction 1 (call operand (nth instruction 1)))
        instruction)))

(fn operand-renamed (operand names)
  (if (int? operand)
      (if (has-key? names operand) (get names operand) operand)
      (and (list? operand) (= (first operand) :mem))
      (let ((based (put-nth operand 1 (operand-renamed (nth operand 1) names))))
        (if (> (length operand) 3) (put-nth based 3 (operand-renamed (nth operand 3) names)) based))
      operand))

(fn little (n count :unsigned false)
  (let ((bits (* 8 count))
        (n (if (if unsigned (<= 0 n (- (pow 2 bits) 1)) (fits? n bits))
               (mod n (pow 2 bits))
               (error (string n
                              " does not fit in "
                              bits
                              (if unsigned " unsigned" " signed")
                              " bits"))))
        (made ()))
    (for (_ count)
      (set made (cons (mod n 256) made)
           n (div n 256)))
    (reverse made)))

(fn fits? (n bits)
  (let ((half (pow 2 (- bits 1))))
    (<= (- half) n (- half 1))))

(fn register-number (register)
  (get register-numbers register))

(fn rm-parts (reg rm)
  (let ((field (* 8 (mod reg 8))))
    (if (keyword? rm)
        (let ((number (register-number rm)))
          (list (div reg 8) 0 (div number 8) (list (+ 192 field (mod number 8)))))
        (not (= (first rm) :mem))
        (list (div reg 8)
              0
              0
              (list (+ 5 field) (list :rel (if (= (first rm) :label) (block-label (nth rm 1)) rm))))
        (let ((base (register-number (nth rm 1)))
              (disp (nth rm 2))
              (index (if (> (length rm) 3) (register-number (nth rm 3)) false))
              (low (mod base 8))
              (mode (if (and (= disp 0) (not (= low 5))) 0 (fits? disp 8) 1 2))
              (sib (if index
                       (list (+ (* 64 (position (is (nth rm 4)) '(1 2 4 8)))
                                (* 8 (mod index 8))
                                low))
                       (= low 4)
                       '(36)
                       ())))
          (list (div reg 8)
                (if index (div index 8) 0)
                (div base 8)
                (append (list (+ (* 64 mode) field (if (empty? sib) low 4)))
                        sib...
                        (if (= mode 0) () (= mode 1) (little disp 1) (little disp 4))...))))))

(fn encoded (w opcode reg rm more :force false)
  (let (((r x b tail) (rm-parts (if (keyword? reg) (register-number reg) reg) rm))
        (rex (+ (* 8 w) (* 4 r) (* 2 x) b)))
    (append (if (or force (> rex 0)) (list (+ 64 rex)) ()) opcode... tail... more...)))

(fn immediate? (operand)
  (and (list? operand) (= (first operand) :imm)))

(fn mov-encoded (into from)
  (if (and (keyword? into) (keyword? from))
      (if (= into from) () (encoded 1 '(137) from into ()))
      (and (keyword? into) (immediate? from))
      (let ((n (nth from 1))
            (number (register-number into)))
        (if (<= 0 n 4294967295)
            (append (if (> number 7) '(65) ())
                    (+ 184 (mod number 8))
                    (little n 4 :unsigned true)...)
            (fits? n 32)
            (encoded 1 '(199) 0 into (little n 4))
            (append (list (+ 72 (div number 8)) (+ 184 (mod number 8))) (little n 8)...)))
      (keyword? into)
      (encoded 1 '(139) into from ())
      (immediate? from)
      (encoded 1 '(199) 0 into (little (nth from 1) 4))
      (encoded 1 '(137) from into ())))

(fn arithmetic-encoded (digit operand n w)
  (if (fits? n 8)
      (encoded w '(131) digit operand (little n 1))
      (encoded w '(129) digit operand (little n 4))))

(fn compare-encoded (left right)
  (if (immediate? right)
      (arithmetic-encoded 7 left (nth right 1) 1)
      (keyword? right)
      (encoded 1 '(57) right left ())
      (encoded 1 '(59) left right ())))

(fn pushed (register)
  (let ((number (register-number register)))
    (append (if (> number 7) '(65) ()) (+ 80 (mod number 8)))))

(fn popped (register)
  (let ((number (register-number register)))
    (append (if (> number 7) '(65) ()) (+ 88 (mod number 8)))))

(fn moved-if (condition into from)
  (encoded 1 (list 15 (+ 64 (get conditions condition))) into from ()))

(fn entry-reached (machine digit)
  (encoded 0 '(255) digit (list :mem :rax (get machine :offsets :entry)) ()))

(fn jumped-to (label)
  (list 233 (list :rel label)))

(fn branched-to (condition label)
  (list 15 (+ 128 (get conditions condition)) (list :rel label)))

(fn mark (where index)
  (string "m" (join where :separator ".") "." index))

(fn block-label (number)
  (string "b" number))

(fn kinds-mask (machine named)
  (reduce (fn (mask kind) (+ mask (pow 2 (get machine :kinds kind)))) named 0))

(fn counted-mask (machine)
  (kinds-mask machine
              (difference (set-of (keys (get machine :kinds))...)
                          (set-of (get machine :plain)...))))

(fn place-of (machine name)
  (first (get machine :functions name)))

(fn rust-call (place)
  (encoded 0 '(255) 2 (list :mem :r15 (* 8 place)) ()))

(fn rust-stub (machine name pair back)
  (let (((tag payload) pair)
        (source (fn (register)
                  (let ((at (position (is register) saved)))
                    (if at (list :mem :rsp (* 8 (- 7 at))) register)))))
    (append (map 'pushed saved)
            (list (mov-encoded :rsi (call source tag))
                  (mov-encoded :rdx (call source payload))
                  (mov-encoded :rdi :r15)
                  (rust-call (place-of machine name)))...
            (map 'popped (reverse saved))...
            (jumped-to back))))

(fn retained-items (machine tag payload where)
  (let ((offsets (get machine :offsets))
        ((done counting slow) (map (partial mark where) 3))
        (count (list :mem payload (get offsets :count))))
    (list (list (mov-encoded :r11 (imm (counted-mask machine)))
                (encoded 1 '(15 163) tag :r11 ())
                (branched-to :ae done)
                (mov-encoded :r11 (imm (kinds-mask machine (get machine :stamped))))
                (encoded 1 '(15 163) tag :r11 ())
                (branched-to :ae counting)
                (mov-encoded :r11 tag)
                (encoded 1 '(193) 5 :r11 '(32))
                (encoded 0 '(59) :r11 (list :mem payload (get offsets :generation)) ())
                (branched-to :ne slow)
                (list :define counting)
                (encoded 0 '(131) 0 count '(1))
                (encoded 0 '(131) 3 count '(0))
                (list :define done))
          (cons (list :define slow) (rust-stub machine :retain (list tag payload) done)))))

(fn released-items (machine tag payload where)
  (let (((done slow) (map (partial mark where) 2))
        (count (list :mem payload (get machine :offsets :count))))
    (list (list (mov-encoded :r11 (imm (counted-mask machine)))
                (encoded 1 '(15 163) tag :r11 ())
                (branched-to :ae done)
                (encoded 0 '(139) :r11 count ())
                (encoded 0 '(131) 7 :r11 '(1))
                (branched-to :e slow)
                (encoded 0 '(131) 7 :r11 '(255))
                (branched-to :e done)
                (encoded 0 '(255) 1 count ())
                (list :define done))
          (cons (list :define slow) (rust-stub machine :release (list tag payload) done)))))

(fn bound-items (machine index where)
  (let (((again empty) (map (partial mark where) 2)))
    (list (list (list :define again)
                (mov-encoded :rax (list :constant index 0))
                (mov-encoded :rax (list :mem :rax 0))
                (compare-encoded :rax (imm 0))
                (branched-to :e empty))
          (list (list :define empty)
                (mov-encoded :rsi (imm (get machine :kinds :integer)))
                (mov-encoded :rdx (list :constant index 8))
                (mov-encoded :rdi :r15)
                (rust-call (place-of machine :undefined-call))
                (jumped-to again)))))

(fn arguments-stacked ()
  (append (list (popped :r11)) (map 'pushed '(:r9 :r8 :rcx :rdx :rsi :rdi :r11))...))

(fn entered-items (function machine where)
  (let ((shape (get function :shape))
        (frame (get function :frame))
        (more (get shape :more))
        (wrong (mark where 0))
        (framed (list (pushed :rbp) (mov-encoded :rbp :rsp)))
        (opened (if (> frame 0) (list (arithmetic-encoded 5 :rsp frame 1)) ()))
        (checked (list (arithmetic-encoded 7 :r10 (get shape :required) 1)
                       (branched-to (if more :l :ne) wrong))))
    (list (if more
              (append (arguments-stacked) framed... opened... checked...)
              (append checked framed... opened...))
          (append (list (list :define wrong))
                  (if more () (append (arguments-stacked) framed...))...
                  (list (arithmetic-encoded 5 :rsp 16 1)
                        (mov-encoded (list :mem :rsp 0) :r10)
                        (encoded 1 '(141) :r9 (list :mem :rbp 16) ())
                        (mov-encoded :rsi (imm (get machine :kinds :function)))
                        (mov-encoded :rdx :rax)
                        (mov-encoded :rcx (imm (get machine :kinds :integer)))
                        (mov-encoded :r8 :r10)
                        (mov-encoded :rdi :r15)
                        (rust-call (place-of machine :wrong-count))
                        '(15 11))...))))

(fn region-left-items (machine offset where)
  (let ((offsets (get machine :offsets))
        ((again done) (map (partial mark where) 2))
        (chain (list :mem :r15 (get offsets :chain)))
        ((items cold) (released-items machine :rax :rdx (append where 1))))
    (list (append (list (list :define again)
                        (mov-encoded :rax chain)
                        (compare-encoded :rax (list :mem :rbp offset))
                        (branched-to :e done)
                        (mov-encoded :rcx (list :mem :rax (get offsets :previous)))
                        (mov-encoded chain :rcx)
                        (mov-encoded :rax (list :mem :rax (+ (get offsets :value) 8)))
                        (mov-encoded :r10 (imm 0))
                        (entry-reached machine 2))
                  items...
                  (jumped-to again)
                  (list :define done)
                  (mov-encoded :rsp (list :mem :rbp (+ offset 8))))
          cold)))

(fn top-items (function into scratch)
  (let ((shape (get function :shape)))
    (if (get shape :more)
        (list (mov-encoded scratch (list :mem :rbp (get shape :slots :count)))
              (mov-encoded into (imm 3))
              (compare-encoded scratch into)
              (moved-if :l scratch into)
              (encoded 1 '(193) 4 scratch '(4))
              (encoded 1 '(141) into (list :mem :rbp 16 scratch 1) ()))
        (list (encoded 1
                       '(141)
                       into
                       (list :mem :rbp (+ 16 (* 16 (max 0 (- (get shape :required) 3)))))
                       ())))))

(fn returned-items (function)
  (let ((shape (get function :shape)))
    (if (get shape :more)
        (append (top-items function :rsi :rcx)
                (mov-encoded :r11 (list :mem :rbp 8))
                (mov-encoded :rbp (list :mem :rbp 0))
                (encoded 1 '(141) :rsp (list :mem :rsi -8) ())
                (mov-encoded (list :mem :rsp 0) :r11)
                '(195))
        (let ((popping (* 16 (max 0 (- (get shape :required) 3)))))
          (list (mov-encoded :rsp :rbp)
                (popped :rbp)
                (if (= popping 0) '(195) (cons 194 (little popping 2 :unsigned true))))))))

(fn tail-items (function machine staged)
  (append (list (mov-encoded :r11 (list :mem :rbp 8))
                (mov-encoded :rbx (list :mem :rbp 0)))
          (top-items function :r12 :r13)...
          (chain (map (fn (index)
                        (chain (map (fn (half)
                                      (list (mov-encoded :r13
                                                         (list :mem :rsp (+ (* 16 index) half)))
                                            (mov-encoded (list :mem
                                                               :r12
                                                               (+ (* 16 (- index staged)) half))
                                                         :r13)))
                                    '(0 8))))
                      (reverse (collect staged))))...
          (encoded 1 '(141) :rsp (list :mem :r12 (- -8 (* 16 staged))) ())
          (mov-encoded (list :mem :rsp 0) :r11)
          (mov-encoded :rbp :rbx)
          (entry-reached machine 4)))

(fn instruction-items (instruction function machine where)
  (let ((op (first instruction)))
    (if (= op :mov)
        (list (list (mov-encoded (nth instruction 1) (nth instruction 2))) ())
        (= op :lea)
        (list (list (encoded 1 '(141) (nth instruction 1) (nth instruction 2) ())) ())
        (= op :cmp)
        (list (list (compare-encoded (nth instruction 1) (nth instruction 2))) ())
        (= op :cmov)
        (list (list (moved-if (nth instruction 1) (nth instruction 2) (nth instruction 3))) ())
        (= op :sub)
        (list (list (arithmetic-encoded 5 (nth instruction 1) (nth (nth instruction 2) 1) 1)) ())
        (= op :stack)
        (let ((n (nth instruction 1)))
          (list (list (if (< n 0)
                          (arithmetic-encoded 5 :rsp (- n) 1)
                          (arithmetic-encoded 0 :rsp n 1)))
                ()))
        (= op :call-rust)
        (list (list (rust-call (nth instruction 1))) ())
        (= op :call-ashly)
        (list (list (entry-reached machine 2)) ())
        (= op :retain)
        (retained-items machine (nth instruction 1) (nth instruction 2) where)
        (= op :release)
        (released-items machine (nth instruction 1) (nth instruction 2) where)
        (= op :binding)
        (bound-items machine (nth instruction 1) where)
        (= op :enter)
        (entered-items function machine where)
        (= op :leave-region)
        (region-left-items machine (nth instruction 1) where)
        (list () ()))))

(fn exit-items (exit function machine next)
  (let ((op (first exit))
        (onward (fn (number) (if (= number next) () (list (jumped-to (block-label number)))))))
    (if (= op :jump)
        (call onward (nth exit 1))
        (= op :branch)
        (let (((_ tag then else) exit)
              (test (encoded 0
                             '(128)
                             7
                             tag
                             (little (get machine :kinds :false) 1 :unsigned true)
                             :force (<= 4 (register-number tag) 7))))
          (if (= else next)
              (list test (branched-to :ne (block-label then)))
              (append (list test (branched-to :e (block-label else))) (call onward then)...)))
        (= op :switch)
        (let (((_ index targets) exit))
          (append (chain (map (fn ((at target))
                                (list (compare-encoded index (imm at))
                                      (branched-to :e (block-label target))))
                              (zip (collect (- (length targets) 1)) targets)))
                  (call onward (first (reverse targets)))...))
        (= op :return)
        (returned-items function)
        (= op :tail)
        (tail-items function machine (nth exit 2))
        (= op :trap)
        '((15 11))
        (call onward (nth exit 1)))))

(fn encoded-form (function machine)
  (let ((blocks (collect (get function :blocks)))
        (assignment (get function :assignment))
        (items ())
        (cold ()))
    (for ((block next)
          (zip blocks (append (map (fn (block) (get block :number)) (rest blocks)) false)))
      (let ((number (get block :number)))
        (set items (cons (list :define (block-label number)) items))
        (for ((instruction position)
              (zip (get block :instructions) (collect (length (get block :instructions)))))
          (let (((made aside) (instruction-items (instruction-renamed instruction assignment)
                                                 function
                                                 machine
                                                 (list number position))))
            (set items (append (reverse made) items...)
                 cold (append (reverse aside) cold...))))
        (set items (append (reverse (exit-items (instruction-renamed (get block :exit) assignment)
                                                function
                                                machine
                                                next))
                           items...))))
    (code-object :code (machine-bytes (reverse (append cold items...)))
                 :constants (get function :constants)
                 :nested (get function :nested))))

(fn machine-bytes (all)
  (let ((items (remove 'empty? all))
        (addresses {})
        (at 0)
        (sizes (map (fn (item)
                      (if (= (first item) :define)
                          0
                          (reduce (fn (size part) (+ size (if (int? part) 1 4))) item 0)))
                    items)))
    (for ((item size) (zip items sizes))
      (if (= (first item) :define)
          (set addresses (put addresses (nth item 1) at))
          (set at (+ at size))))
    (let ((table (* 16 (div (+ at 15) 16)))
          (bytes ())
          (here 0))
      (for ((item size) (zip items sizes))
        (if (= (first item) :define)
            ()
            (let ((end (+ here size)))
              (for (part item)
                (if (int? part)
                    (set bytes (cons part bytes))
                    (let ((target (nth part 1))
                          (address (if (string? target)
                                       (get addresses target)
                                       (+ table (* 16 (nth target 1)) (nth target 2)))))
                      (set bytes (append (reverse (little (- address end) 4)) bytes...)))))
              (set here end))))
      (collect (reverse bytes) :as (vector :uint8)))))
