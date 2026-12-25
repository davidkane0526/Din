"""从标准输入读原文，让本机的 Ollama 翻译，译文写到标准输出。"""

import json
import sys
import urllib.request

to, model = sys.argv[1:3]
language = "Simplified Chinese" if to == "zh-CN" else "English"
prompt = (
    f"Translate the text into {language}. Keep the line breaks. "
    "Reply with the translation only."
)
body = {
    "model": model,
    "stream": False,
    "messages": [
        {"role": "system", "content": prompt},
        {"role": "user", "content": sys.stdin.read()},
    ],
}
request = urllib.request.Request(
    "http://127.0.0.1:11434/api/chat",
    json.dumps(body).encode(),
    {"Content-Type": "application/json"},
)
with urllib.request.urlopen(request) as response:
    print(json.load(response)["message"]["content"])
