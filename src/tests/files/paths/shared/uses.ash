(require @json :as json)
(export twice)
(fn twice (x) (list (#json/parse x) (#json/parse x)))
