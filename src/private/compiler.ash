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
