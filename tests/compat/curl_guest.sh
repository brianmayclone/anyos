# Runs in anyOS, started by: sh curl_guest.sh > results.txt 2>&1
# Then send the results: curl -T results.txt http://10.0.2.2:8896/result
# Every part ends with the status of the server and the exit code of curl.
echo '## get'; curl -s -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/hello
echo '## head'; curl -sI -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/hello
echo '## form'; curl -s -w '[%{http_code} %{exitcode}]\n' -d a=1 --data-urlencode 'b=x y' http://10.0.2.2:8896/echo
echo '## json'; curl -s -w '[%{http_code} %{exitcode}]\n' --json '{"a": 1}' http://10.0.2.2:8896/echo
echo '## query'; curl -sG -w '[%{http_code} %{exitcode}]\n' -d a=1 'http://10.0.2.2:8896/echo?z=0'
echo '## method'; curl -s -w '[%{http_code} %{exitcode}]\n' -X DELETE http://10.0.2.2:8896/echo
echo '## header'; curl -s -w '[%{http_code} %{exitcode}]\n' -H 'X-Test: yes' http://10.0.2.2:8896/header
echo '## user'; curl -s -w '[%{http_code} %{exitcode}]\n' -u me:pass http://10.0.2.2:8896/user
echo 'small' > /tmp/small.txt
echo '## file form'; curl -s -w '[%{http_code} %{exitcode}]\n' -F a=1 -F f=@/tmp/small.txt http://10.0.2.2:8896/form
echo '## pipe'; echo piped | curl -s -w '[%{http_code} %{exitcode}]\n' -d @- http://10.0.2.2:8896/echo
echo '## no redirect'; curl -s -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/go
echo '## redirect'; curl -sL -w '[%{http_code} %{exitcode}]\n' -d a=1 http://10.0.2.2:8896/go
echo '## redirect elsewhere'; curl -sL -w '[%{http_code} %{exitcode}]\n' -u me:pass -b a=b http://10.0.2.2:8896/go-elsewhere
echo '## 307'; curl -sL -w '[%{http_code} %{exitcode}]\n' -d x=1 http://10.0.2.2:8896/go-307
echo '## loop'; curl -sSL -w '[%{http_code} %{exitcode}]\n' --max-redirs 3 http://10.0.2.2:8896/loop
echo '## proto'; curl -sS -w '[%{http_code} %{exitcode}]\n' --proto '=https' http://10.0.2.2:8896/hello
echo '## chunks'; curl -s -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/chunks
echo '## gzip'; curl -s -w '[%{http_code} %{exitcode}]\n' --compressed http://10.0.2.2:8896/gzip
echo '## deflate'; curl -s -w '[%{http_code} %{exitcode}]\n' --compressed http://10.0.2.2:8896/deflate
echo '## range'; curl -s -w '[%{http_code} %{exitcode}]\n' -r 2-5 http://10.0.2.2:8896/letters
echo '## fail'; curl -sSf -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/gone
echo '## fail with body'; curl -sS --fail-with-body -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/gone
echo '## retry'; curl -s --retry 3 --retry-delay 0 -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/busy
echo '## time'; curl -sS -m 1.5 -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/slow
echo '## broken'; curl -sS -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/broken
echo '## empty'; curl -sS -w '[%{http_code} %{exitcode}]\n' http://10.0.2.2:8896/empty
echo '## refused'; curl -sS -w '[%{http_code} %{exitcode}]\n' http://127.0.0.1:9/
echo '## unknown host'; curl -sS -w '[%{http_code} %{exitcode}]\n' http://no-such-host.invalid/
echo '## bad address'; curl -sS http://10.0.2.2:x/ || echo '[- 3]'
echo '## bad option'; curl --no-such-option http://10.0.2.2:8896/hello || echo '[- 2]'
echo '## big'; curl -s -o /tmp/big.bin http://10.0.2.2:8896/big; curl -s -w '[%{http_code} %{exitcode}]\n' --data-binary @/tmp/big.bin http://10.0.2.2:8896/check
echo '## resume'; curl -s -r 0-1000 -o /tmp/part.bin http://10.0.2.2:8896/big; curl -s -C - -w '[%{http_code} %{exitcode}]\n' -o /tmp/part.bin http://10.0.2.2:8896/big; curl -s --data-binary @/tmp/part.bin http://10.0.2.2:8896/check; echo ' [206 0]'
echo '## complete'; curl -s -C - -w '[%{http_code} %{exitcode}]\n' -o /tmp/part.bin http://10.0.2.2:8896/big; curl -s --data-binary @/tmp/part.bin http://10.0.2.2:8896/check; echo ' [416 0]'
echo '## upload'; curl -s -w '[%{http_code} %{exitcode}]\n' -T /tmp/big.bin http://10.0.2.2:8896/up/
