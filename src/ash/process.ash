(export run start lines environment)

(fn run (command :input false :directory false :environment false)
  (inner process-run command input directory environment))

(fn start (command :input false :directory false :environment false)
  (inner process-start command input directory environment))

(fn lines (process)
  (stream (fn (end) (inner process-line process end))))

(const environment (inner process-environment))
