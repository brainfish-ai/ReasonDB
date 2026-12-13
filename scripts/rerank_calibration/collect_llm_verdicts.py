# Step 1 of rerank threshold calibration: run the 12 insurance REASON queries against a server started with
import json, re, sys, urllib.request
base="http://127.0.0.1:4466"
src="crates/reasondb-bench/src/bin/reasondb_bench_insurance.rs"
qs=re.findall(r'query: "([^"]+)",\n\s+min_results', open(src).read())
out=[]
for q in qs:
    rql=f"SELECT * FROM aia_insurance REASON '{q}' LIMIT 5"
    req=urllib.request.Request(base+"/v1/query",data=json.dumps({"query":rql}).encode(),headers={"content-type":"application/json"})
    r=json.load(urllib.request.urlopen(req,timeout=180))
    ids=[]
    for d in r.get("documents",[]):
        for n in d.get("matched_nodes",[]):
            ids.append({"id":n.get("node_id") or n.get("id"),"conf":n.get("confidence")})
    out.append({"query":q,"relevant":ids,"keys":list(r["documents"][0]["matched_nodes"][0].keys()) if r.get("documents") else None})
    print(len(qs), q[:50], len(ids), flush=True)
json.dump(out,open("./llm_verdicts.json","w"),indent=1)
