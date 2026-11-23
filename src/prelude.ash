(macro and (a b &rest more)
  (if (empty? more)
      `(if ,a ,b false)
      `(if ,a (and ,b ,@more) false)))

(macro or (a b &rest more)
  (let ((value (gensym)))
    `(let ((,value ,a))
       (if ,value ,value ,(if (empty? more) b `(or ,b ,@more))))))
