# What a sender sees after its peer closed, or reset, with bytes unread (the TLS case, as TCP).
import socket, struct, threading, time, collections, platform, sys
def one(how, drop):
    l=socket.socket(); l.bind(('127.0.0.1',0)); l.listen()
    c=socket.create_connection(l.getsockname()); s,_=l.accept()
    c.setblocking(False); sent=0; t=time.time()
    while time.time()-t<0.5:
        try: sent+=c.send(b'x'*65536)
        except BlockingIOError: time.sleep(.005)
    if how=='reset': s.setsockopt(socket.SOL_SOCKET,socket.SO_LINGER,struct.pack('ii',1,0))
    else:
        s.setblocking(False); taken=0
        while taken<drop:
            try: d=s.recv(16384)
            except BlockingIOError: break
            if not d: break
            taken+=len(d)
    s.close(); time.sleep(.7); r=[]
    for _ in range(4):
        try: r.append('ok' if c.send(b'y'*16000) else '0')
        except OSError as e: r.append(type(e).__name__)
        time.sleep(.001)
    c.close(); l.close(); return sent>>20,' '.join(r)
for how,drop in (('close',1<<20),('close',0),('reset',0)):
    out=[]; ts=[threading.Thread(target=lambda: out.append(one(how,drop))) for _ in range(10)]
    for _ in range(4):
        ts=[threading.Thread(target=lambda: out.append(one(how,drop))) for _ in range(10)]
        [t.start() for t in ts]; [t.join() for t in ts]
    print(platform.system(),how,'drops',drop,'filled MiB',sorted({a for a,_ in out}),collections.Counter(b for _,b in out),flush=True)
