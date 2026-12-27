;;; TongCai Classic - optional, standalone AutoCAD text export.
;;; Load manually if needed. No startup registration, no drawing modifications.
;;; Select TEXT, MTEXT and attributed INSERTs. A candidate is NOT a validated line number.
(defun tc:extract-text (data / value pair)
  (setq value "")
  (foreach pair data
    (if (member (car pair) '(3 1))
      (setq value (strcat value (cdr pair)))))
  value)
(defun tc:accept (s prior / n i ch)
  (setq n 0 i 1)
  (while (<= i (strlen s))
    (setq ch (substr s i 1))
    (if (or (= ch "-") (= ch "\U+FF0D")) (setq n (1+ n)))
    (setq i (1+ i)))
  (if (and (>= n 3) (not (member s prior))) (cons s prior) prior))
(defun c:TCID (/ *error* ss i obj data objtype file fd lines text next d)
  (defun *error* (msg)
    (if fd (progn (close fd) (setq fd nil)))
    (if msg (princ (strcat "\nTCID: " msg)))
    (princ))
  (princ "\nSelect TEXT, plain MTEXT or blocks with tag attributes: ")
  (setq ss (ssget '((0 . "TEXT,MTEXT,INSERT,ATTRIB"))))
  (if ss
    (progn
      (setq i 0 lines nil)
      (repeat (sslength ss)
        (setq obj (ssname ss i) data (entget obj) objtype (cdr (assoc 0 data)))
        (cond
          ((= objtype "INSERT")
           (if (= (cdr (assoc 66 data)) 1)
             (progn
               (setq next (entnext obj))
               (while (and next (= "ATTRIB" (cdr (assoc 0 (setq d (entget next))))))
                 (setq lines (tc:accept (cdr (assoc 1 d)) lines) next (entnext next))))))
          ((= objtype "MTEXT") (setq lines (tc:accept (tc:extract-text data) lines)))
          (T (if (assoc 1 data) (setq lines (tc:accept (cdr (assoc 1 data)) lines)))))
        (setq i (1+ i)))
      (if lines
        (progn
          (setq file (getfiled "Save pipe tag candidates" "TC-pipe-tags.txt" "txt" 1))
          (if file
            (if (setq fd (open file "w"))
              (progn
                (foreach text (reverse lines) (write-line text fd))
                (close fd)
                (setq fd nil)
                (princ (strcat "\nExported " (itoa (length lines)) " candidates to " file)))
              (princ "\nCannot open the selected output file."))))
        (princ "\nNo candidates with at least three hyphens."))))
  (princ))
(princ "\nTCID is available. Run TCID to export pipe tag candidates.")
(princ)
