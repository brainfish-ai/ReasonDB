# bge-reranker-v2-m3 cascade score calibration (2026-12-14)

Output of scripts/rerank_calibration/analyze.py on the 12 insurance REASON cases. Relevant = candidate the LLM (gpt-6-luna, always-escalate run) kept in the final results.

~~~
30 batches
What is the waiting period for income  n=25 top=  7.80 rel=1 relmax=1.30 relmean=1.30 nonmean=2.56
What is the waiting period for income  n=25 top=  7.48 rel=3 relmax=1.32 relmean=0.64 nonmean=0.83
What is the waiting period for income  n=25 top=  6.27 rel=0 relmax=- relmean=- nonmean=0.48
What is the waiting period for income  n=25 top=  5.17 rel=3 relmax=4.62 relmean=2.47 nonmean=1.42
What is the maximum benefit amount for n=25 top=  6.84 rel=1 relmax=-0.60 relmean=-0.60 nonmean=1.68
What is the maximum benefit amount for n=25 top=  7.37 rel=1 relmax=6.45 relmean=6.45 nonmean=1.41
What is the maximum benefit amount for n= 1 top=  7.08 rel=0 relmax=- relmean=- nonmean=7.08
What exclusions apply to income protec n=25 top=  4.88 rel=2 relmax=4.88 relmean=2.32 nonmean=0.21
What exclusions apply to income protec n=25 top=  6.62 rel=1 relmax=6.62 relmean=6.62 nonmean=0.36
What exclusions apply to income protec n= 1 top=  8.23 rel=1 relmax=8.23 relmean=8.23 nonmean=-
What exclusions apply to income protec n= 4 top=  1.72 rel=3 relmax=1.72 relmean=-0.51 nonmean=-0.82
What are the premium rates or payment  n=25 top=  6.35 rel=4 relmax=2.38 relmean=0.67 nonmean=1.07
What are the premium rates or payment  n=25 top=  8.17 rel=3 relmax=6.89 relmean=1.63 nonmean=0.15
What are the premium rates or payment  n=25 top=  4.50 rel=2 relmax=-0.33 relmean=-1.11 nonmean=-1.48
What happens to a claim if the insured n=25 top=  4.37 rel=0 relmax=- relmean=- nonmean=-1.55
What happens to a claim if the insured n=25 top=  6.93 rel=0 relmax=- relmean=- nonmean=-0.74
Under what circumstances can the insur n=25 top=  7.58 rel=2 relmax=-0.10 relmean=-0.23 nonmean=-1.94
Under what circumstances can the insur n=25 top=  7.10 rel=1 relmax=0.81 relmean=0.81 nonmean=-3.07
How do the income care plus policy and n=25 top=  6.65 rel=0 relmax=- relmean=- nonmean=-3.10
How do the income care plus policy and n= 1 top=  0.60 rel=0 relmax=- relmean=- nonmean=0.60
What changes were made to the priority n=25 top=  1.89 rel=0 relmax=- relmean=- nonmean=-1.52
What changes were made to the priority n= 2 top=  1.86 rel=0 relmax=- relmean=- nonmean=1.63
If a person has a pre-existing mental  n=25 top=  8.13 rel=0 relmax=- relmean=- nonmean=-0.23
If a person has a pre-existing mental  n= 3 top= -0.10 rel=0 relmax=- relmean=- nonmean=-3.90
What benefit is payable if someone bec n=25 top=  6.12 rel=0 relmax=- relmean=- nonmean=-1.38
What benefit is payable if someone bec n= 3 top= -1.10 rel=0 relmax=- relmean=- nonmean=-1.45
List all the different types of insura n=25 top=  6.88 rel=0 relmax=- relmean=- nonmean=-0.99
List all the different types of insura n= 5 top=  0.90 rel=0 relmax=- relmean=- nonmean=-0.99
What are the key differences between t n=25 top=  7.59 rel=0 relmax=- relmean=- nonmean=-1.46
What are the key differences between t n= 3 top= -0.38 rel=0 relmax=- relmean=- nonmean=-6.07
relevant 28 min -2.63 p10 -1.13 p25 -0.60 p50 0.60 p75 2.82 p90 6.62 max 8.23
not 520 min -10.10 p10 -4.57 p25 -2.62 p50 -0.43 p75 1.37 p90 3.93 max 8.17
bin   rel  non
[-20, -6)   0  21
[ -6, -4)   0  55
[ -4, -2)   1  81
[ -2,  0)  13 130
[  0,  1)   2  80
[  1,  2)   3  51
[  2,  3)   3  25
[  3,  4)   0  26
[  4,  5)   2  18
[  5,  6)   0   9
[  6,  7)   3  14
[  7,  8)   0   8
[  8, 20)   1   2
policy: T (top-score escalate below), A (accept cutoff in confident batches)
T=0.55 esc_cands=1.6% esc_batches=3/30 | A=0.3 tp14 fp212 fn14 | A=2.0 tp9 fp102 fn19 | A=4.0 tp6 fp51 fn22 | A=0.6 tp14 fp190 fn14
T=2.00 esc_cands=8.4% esc_batches=8/30 | A=0.3 tp13 fp202 fn12 | A=2.0 tp9 fp102 fn16 | A=4.0 tp6 fp51 fn19 | A=2.0 tp9 fp102 fn16
T=3.00 esc_cands=8.4% esc_batches=8/30 | A=0.3 tp13 fp202 fn12 | A=2.0 tp9 fp102 fn16 | A=4.0 tp6 fp51 fn19 | A=3.0 tp6 fp77 fn19
T=4.00 esc_cands=8.4% esc_batches=8/30 | A=0.3 tp13 fp202 fn12 | A=2.0 tp9 fp102 fn16 | A=4.0 tp6 fp51 fn19 | A=4.0 tp6 fp51 fn19
T=5.00 esc_cands=22.1% esc_batches=11/30 | A=0.3 tp12 fp175 fn9 | A=2.0 tp8 fp93 fn13 | A=4.0 tp5 fp48 fn16 | A=5.0 tp4 fp33 fn17
T=5.50 esc_cands=26.6% esc_batches=12/30 | A=0.3 tp10 fp159 fn8 | A=2.0 tp6 fp86 fn12 | A=4.0 tp4 fp46 fn14 | A=5.5 tp4 fp27 fn14
T=6.00 esc_cands=26.6% esc_batches=12/30 | A=0.3 tp10 fp159 fn8 | A=2.0 tp6 fp86 fn12 | A=4.0 tp4 fp46 fn14 | A=6.0 tp4 fp24 fn14
T=6.50 esc_cands=40.3% esc_batches=15/30 | A=0.3 tp8 fp128 fn6 | A=2.0 tp4 fp73 fn10 | A=4.0 tp4 fp38 fn10 | A=6.5 tp3 fp19 fn11
T=7.00 esc_cands=63.1% esc_batches=20/30 | A=0.3 tp7 fp83 fn5 | A=2.0 tp3 fp51 fn9 | A=4.0 tp3 fp25 fn9 | A=7.0 tp1 fp10 fn11
T=7.50 esc_cands=77.0% esc_batches=24/30 | A=0.3 tp3 fp52 fn4 | A=2.0 tp2 fp36 fn5 | A=4.0 tp2 fp16 fn5 | A=7.5 tp1 fp6 fn6
T=8.00 esc_cands=90.7% esc_batches=27/30 | A=0.3 tp2 fp20 fn2 | A=2.0 tp2 fp14 fn2 | A=4.0 tp2 fp8 fn2 | A=8.0 tp1 fp2 fn3
T=8.50 esc_cands=100.0% esc_batches=30/30 | A=0.3 tp0 fp0 fn0 | A=2.0 tp0 fp0 fn0 | A=4.0 tp0 fp0 fn0 | A=8.5 tp0 fp0 fn0
T=9.00 esc_cands=100.0% esc_batches=30/30 | A=0.3 tp0 fp0 fn0 | A=2.0 tp0 fp0 fn0 | A=4.0 tp0 fp0 fn0 | A=9.0 tp0 fp0 fn0
candidate-level AUC (reranker score vs LLM-relevant): 0.651
rank of LLM-relevant nodes within reranked batch: median 7.5 top5 share 36% top10 61%
batches with relevant 14 without 16 top-score AUC(batch has relevant) 0.728 mean top rel 6.42 non 3.98
batch top scores sorted [-1.1, -0.38, -0.1, 0.6, 0.9, 1.72, 1.86, 1.89, 4.37, 4.5, 4.88, 5.17, 6.12, 6.27, 6.35, 6.62, 6.65, 6.84, 6.88, 6.93, 7.08, 7.1, 7.37, 7.48, 7.58, 7.59, 7.8, 8.13, 8.17, 8.23]
margin AUC 0.531
~~~
