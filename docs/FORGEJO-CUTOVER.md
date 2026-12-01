# Forgejo cutover

Forgejo is the source of truth for new work. Use
`ssh://git@forgejo.home/reinder/rocx.git` and the Forgejo
[issues](http://forgejo.home/reinder/rocx/issues) and
[pull requests](http://forgejo.home/reinder/rocx/pulls).
GitHub remains the historical source for closed discussions and releases.

The cutover copied all 20 open issues and all 19 open pull requests.
Forgejo preserves the original PR head and base branches, source URLs,
and the open discussion comment. Imported PRs still need Forgejo CI;
historical checks and approvals are not transferred. Bring the migration
commit forward through the stack before qualifying each PR. Do not merge
an obsolete GitHub workflow or restore the GitHub remote as canonical.

| GitHub issue | Forgejo issue | GitHub PR | Forgejo PR |
| ---: | ---: | ---: | ---: |
| 96 | 1 | — | — |
| 135 | 2 | 138 | 22 |
| 137 | 3 | 139 | 23 |
| 140 | 4 | 142 | 24 |
| 141 | 5 | 144 | 25 |
| 143 | 6 | 146 | 26 |
| 145 | 7 | 148 | 27 |
| 147 | 8 | 149 | 28 |
| 150 | 9 | 151 | 29 |
| 152 | 10 | 153 | 30 |
| 154 | 11 | 155 | 31 |
| 156 | 12 | 157 | 32 |
| 158 | 13 | 160 | 33 |
| 159 | 14 | 166 | 36 |
| 161 | 15 | 162 | 34 |
| 163 | 16 | 164 | 35 |
| 165 | 17 | 167 | 37 |
| 168 | 18 | 170 | 38 |
| 169 | 19 | 171 | 39 |
| 172 | 20 | — | — |
| — | — | 76 | 21 |
