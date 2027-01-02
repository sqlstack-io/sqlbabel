# Changelog

## [0.180.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.179.0...v0.180.0) (2027-01-02)


### Features

* **forms:** round floating-point columns to tens and to even, and read more ClickHouse functions ([40846d2](https://github.com/sqlstack-io/sqlbabel/commit/40846d2a52c507ae22cf12156aace0499079539f))


### Bug Fixes

* **forms:** name BigQuery's lost sign of a zero ([bca35c4](https://github.com/sqlstack-io/sqlbabel/commit/bca35c4956a71215e6b268e1a06ea6d3ce4a49d6))

## [0.179.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.178.0...v0.179.0) (2027-01-02)


### Features

* **forms:** round and safely divide floating-point columns, and write shorter SQL ([#1200](https://github.com/sqlstack-io/sqlbabel/issues/1200)) ([1520d21](https://github.com/sqlstack-io/sqlbabel/commit/1520d21acfe67239cf0b73fdc8122f494156c1fd))
* **forms:** translate remainders, rounded divides and calculations inside safe divides ([#1203](https://github.com/sqlstack-io/sqlbabel/issues/1203)) ([abd6ac6](https://github.com/sqlstack-io/sqlbabel/commit/abd6ac60f06a90e803a7d01eb18a6c504f88f73c))


### Bug Fixes

* **forms:** name a floating-point failure that ends as NULL ([#1202](https://github.com/sqlstack-io/sqlbabel/issues/1202)) ([e483870](https://github.com/sqlstack-io/sqlbabel/commit/e483870fbbd8aa16d22549861ce759ffdf3eceb8))
* **snowflake:** distinguish syntax errors from unsupported SQL ([#1204](https://github.com/sqlstack-io/sqlbabel/issues/1204)) ([a06deaf](https://github.com/sqlstack-io/sqlbabel/commit/a06deaf14152d2ff53852e7294dadc451faf1f21))

## [0.178.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.177.0...v0.178.0) (2027-01-01)


### Features

* **forms:** translate the remaining Numbers forms between six warehouses ([#1197](https://github.com/sqlstack-io/sqlbabel/issues/1197)) ([57eab2e](https://github.com/sqlstack-io/sqlbabel/commit/57eab2e84aa2718a974fb46a845977a3f20635ce))
* **tree:** translate whole-number divide and remainder ([#1164](https://github.com/sqlstack-io/sqlbabel/issues/1164)) ([3b8caeb](https://github.com/sqlstack-io/sqlbabel/commit/3b8caebfb194715ddb4213d8124af49a782f69fa))


### Bug Fixes

* **tree:** notice a divide by zero beside a column defined as NULL ([#1163](https://github.com/sqlstack-io/sqlbabel/issues/1163)) ([6dec958](https://github.com/sqlstack-io/sqlbabel/commit/6dec95861ea8cb88a945163abb5d14f763474889))
* **write:** settle the other side before leaving a whole number uncast ([#1165](https://github.com/sqlstack-io/sqlbabel/issues/1165)) ([3f443be](https://github.com/sqlstack-io/sqlbabel/commit/3f443be95a2cd806bd1dbe32d48bda2fedf82b4b))

## [0.177.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.176.0...v0.177.0) (2027-01-01)


### Features

* **tree:** translate ABS and SIGN between all six warehouses ([#1162](https://github.com/sqlstack-io/sqlbabel/issues/1162)) ([d8f52a2](https://github.com/sqlstack-io/sqlbabel/commit/d8f52a296b0ad37883a23d58ed1788168764f181))

## [0.176.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.175.1...v0.176.0) (2027-01-01)


### Features

* **tree:** translate divides that answer NULL or 0 on zero ([#1156](https://github.com/sqlstack-io/sqlbabel/issues/1156)) ([73a9d38](https://github.com/sqlstack-io/sqlbabel/commit/73a9d38245ebc24ecc73b7c51c9cfd3d9aac97fc))

## [0.175.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.175.0...v0.175.1) (2026-12-31)


### Bug Fixes

* **tree:** fail where ClickHouse would give back a number with the wrong sign ([#1159](https://github.com/sqlstack-io/sqlbabel/issues/1159)) ([f66e05b](https://github.com/sqlstack-io/sqlbabel/commit/f66e05b53ee08a4fca5fa7983e23484ce1b05f75))

## [0.175.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.174.0...v0.175.0) (2026-12-31)


### Features

* **tree:** keep calculations inside decimal calculations exact and short ([#1154](https://github.com/sqlstack-io/sqlbabel/issues/1154)) ([afe268a](https://github.com/sqlstack-io/sqlbabel/commit/afe268acef0300e4a42f0b65170a6a7b3508277a))


### Bug Fixes

* **sqlserver:** preserve typed XML spelling and identify invalid zero precision ([#1174](https://github.com/sqlstack-io/sqlbabel/issues/1174)) ([7a4fde5](https://github.com/sqlstack-io/sqlbabel/commit/7a4fde5bd3215a1639f74636ec9c26c18fb22496))
* **tree:** notice every divide by zero on BigQuery, Databricks and PostgreSQL ([#1155](https://github.com/sqlstack-io/sqlbabel/issues/1155)) ([67a6e9c](https://github.com/sqlstack-io/sqlbabel/commit/67a6e9c32f1d380e73e48dda1c1e608e182b854e))

## [0.174.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.173.0...v0.174.0) (2026-12-31)


### Features

* **tree:** round floating-point numbers to whole ones on six warehouses ([#1149](https://github.com/sqlstack-io/sqlbabel/issues/1149)) ([b72f814](https://github.com/sqlstack-io/sqlbabel/commit/b72f814aac6310f951fae9c6022cb68abfa73fbc))


### Bug Fixes

* **sqlserver:** preserve typed XML collection names in casts and columns ([#1160](https://github.com/sqlstack-io/sqlbabel/issues/1160)) ([2170828](https://github.com/sqlstack-io/sqlbabel/commit/21708287409a959d609dfd3dfbfbcf0f91f5042b))

## [0.173.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.172.0...v0.173.0) (2026-12-31)


### Features

* **cli:** check SQL Server syntax without converting it ([#1153](https://github.com/sqlstack-io/sqlbabel/issues/1153)) ([b0c9eb4](https://github.com/sqlstack-io/sqlbabel/commit/b0c9eb4bd27ff3cef02e226e815a748afc1b6dff))
* **tree:** apply two approved known differences ([#1146](https://github.com/sqlstack-io/sqlbabel/issues/1146)) ([8183990](https://github.com/sqlstack-io/sqlbabel/commit/8183990c13a23136ce4d290e1ce203feef19ed9b))
* **tree:** prove floating-point arithmetic on six warehouses ([#1143](https://github.com/sqlstack-io/sqlbabel/issues/1143)) ([56ab8f0](https://github.com/sqlstack-io/sqlbabel/commit/56ab8f02a353100b46c86f30714af9c1a1eec302))
* **tree:** round whole numbers on six warehouses ([#1148](https://github.com/sqlstack-io/sqlbabel/issues/1148)) ([3556e06](https://github.com/sqlstack-io/sqlbabel/commit/3556e06dbc0f849451a7dbeead7b2180a5a6cd67))
* **tree:** translate decimal rounding between six warehouses ([#1145](https://github.com/sqlstack-io/sqlbabel/issues/1145)) ([f1b4f34](https://github.com/sqlstack-io/sqlbabel/commit/f1b4f3445113743a22af2ef702801be02fb03dec))


### Bug Fixes

* **semantics:** infer nested DuckDB types and recursive UNNEST outputs ([#1147](https://github.com/sqlstack-io/sqlbabel/issues/1147)) ([ad0a8f2](https://github.com/sqlstack-io/sqlbabel/commit/ad0a8f2f6404478eed0f77f482108e1376d5ae06))
* **sqlserver:** keep schema and XML collection identifiers case-sensitive when formatting ([#1161](https://github.com/sqlstack-io/sqlbabel/issues/1161)) ([a2ea81c](https://github.com/sqlstack-io/sqlbabel/commit/a2ea81c465b7a512bf8637a8d1cd0d67b54092cf))
* **sqlserver:** name the type when zero length or precision is invalid ([#1157](https://github.com/sqlstack-io/sqlbabel/issues/1157)) ([73c450d](https://github.com/sqlstack-io/sqlbabel/commit/73c450d9c30fbf5a8c910a4340bd31f76719e7a4))

## [0.172.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.171.1...v0.172.0) (2026-12-30)


### Features

* add, subtract and multiply through the shared tree ([#1142](https://github.com/sqlstack-io/sqlbabel/issues/1142)) ([8980c53](https://github.com/sqlstack-io/sqlbabel/commit/8980c536bc6e5b9542cbdad114824399b63268cd))
* **sqlserver:** parse queries, writes and administration and retain type arguments ([#1133](https://github.com/sqlstack-io/sqlbabel/issues/1133)) ([4637664](https://github.com/sqlstack-io/sqlbabel/commit/46376644f7daf00b6dda253a35958284396dbd17))
* **sqlserver:** track recorded syntax and close 13 parser gaps ([#1124](https://github.com/sqlstack-io/sqlbabel/issues/1124)) ([cd6641a](https://github.com/sqlstack-io/sqlbabel/commit/cd6641a7bb2735b8509672c6abe83eb371fcc84a))


### Bug Fixes

* **semantics:** expand DuckDB struct UNNEST and COLUMNS(*) outputs ([#1141](https://github.com/sqlstack-io/sqlbabel/issues/1141)) ([b5c857b](https://github.com/sqlstack-io/sqlbabel/commit/b5c857bc2dd7fb32edc3c1f33b3d3327bebb2579))

## [0.171.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.171.0...v0.171.1) (2026-12-29)


### Bug Fixes

* **snowflake:** preserve literal quotes in PIVOT grouping labels ([#1122](https://github.com/sqlstack-io/sqlbabel/issues/1122)) ([17a3309](https://github.com/sqlstack-io/sqlbabel/commit/17a3309e9a3e8eb2d906faa24742917376e58726))

## [0.171.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.170.0...v0.171.0) (2026-12-29)


### Features

* **clickhouse:** parse 172 more forms and separate Cloud syntax evidence ([#1108](https://github.com/sqlstack-io/sqlbabel/issues/1108)) ([c334263](https://github.com/sqlstack-io/sqlbabel/commit/c334263212fd47603cfb3b394aa0e377e083805f))
* **parse:** expose identifier quoting, spelling and comparison by dialect ([#1113](https://github.com/sqlstack-io/sqlbabel/issues/1113)) ([024cc34](https://github.com/sqlstack-io/sqlbabel/commit/024cc34fdc6aa523a79ffa0991d1821d78607f27))
* **parse:** identify row generators and plain relation names by dialect ([#1110](https://github.com/sqlstack-io/sqlbabel/issues/1110)) ([0501921](https://github.com/sqlstack-io/sqlbabel/commit/0501921f6a78272928e82e837a1c4f4d3a611461))
* read calendar dates from projected offset timestamps ([#1114](https://github.com/sqlstack-io/sqlbabel/issues/1114)) ([206bde8](https://github.com/sqlstack-io/sqlbabel/commit/206bde89d3c0091db0916700eacf86c8d7b64f02))


### Bug Fixes

* read projected SHOW results from live DuckDB objects ([#1107](https://github.com/sqlstack-io/sqlbabel/issues/1107)) ([db0830f](https://github.com/sqlstack-io/sqlbabel/commit/db0830f02b533d486ae1002339c0a9255477c6fd))

## [0.170.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.169.0...v0.170.0) (2026-12-28)


### Features

* **clickhouse:** parse 305 more statement forms ([#1104](https://github.com/sqlstack-io/sqlbabel/issues/1104)) ([133b619](https://github.com/sqlstack-io/sqlbabel/commit/133b6198913467a225c5a5f0e6f3450963c880e0))
* **parse:** read warehouse SQL through one native parser entry ([#1102](https://github.com/sqlstack-io/sqlbabel/issues/1102)) ([600af68](https://github.com/sqlstack-io/sqlbabel/commit/600af68aad87b6635d1d2b80fc0285f1bd774eee))
* **steps:** prove closed catalogue reads and bounded integer casts ([#1101](https://github.com/sqlstack-io/sqlbabel/issues/1101)) ([9137020](https://github.com/sqlstack-io/sqlbabel/commit/91370205443a4f4bb9f8a8a94d1340be4fb8db4c))


### Bug Fixes

* **checks:** accept DuckDB date arithmetic and distinguish BigQuery timestamps ([#1106](https://github.com/sqlstack-io/sqlbabel/issues/1106)) ([ae0b0fa](https://github.com/sqlstack-io/sqlbabel/commit/ae0b0fab1999f4bb67be820e7cd34b6795855069))
* **coverage:** require proof for each cast and vary timestamp inputs ([#1103](https://github.com/sqlstack-io/sqlbabel/issues/1103)) ([78df322](https://github.com/sqlstack-io/sqlbabel/commit/78df3222cf83e121390bee511ce38be305035ecb))

## [0.169.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.168.0...v0.169.0) (2026-12-28)


### Features

* **clickhouse:** check decimal bounds on open integer inputs ([#1072](https://github.com/sqlstack-io/sqlbabel/issues/1072)) ([5c19dbd](https://github.com/sqlstack-io/sqlbabel/commit/5c19dbd8770ae0759944b4d81101b66f19524799))
* **steps:** use shared decimal division for folded literal divisors ([#1094](https://github.com/sqlstack-io/sqlbabel/issues/1094)) ([e79e18e](https://github.com/sqlstack-io/sqlbabel/commit/e79e18ee928d81611a62e146b10e28c147a9d163))


### Bug Fixes

* **coverage:** require runtime reads for open setup credit ([#1098](https://github.com/sqlstack-io/sqlbabel/issues/1098)) ([3def638](https://github.com/sqlstack-io/sqlbabel/commit/3def63858ca1fbc29a4879c5e803f7af810ffd5b))
* **lineage:** recognise dialect aggregates and Databricks ORDER BY ALL ([#1096](https://github.com/sqlstack-io/sqlbabel/issues/1096)) ([d72acd9](https://github.com/sqlstack-io/sqlbabel/commit/d72acd98b793d66309746ab52232cc57e2c008cb))

## [0.168.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.167.0...v0.168.0) (2026-12-28)


### Features

* **bigquery:** convert closed metrics and warn on decimal result precision ([#1087](https://github.com/sqlstack-io/sqlbabel/issues/1087)) ([0cfbceb](https://github.com/sqlstack-io/sqlbabel/commit/0cfbceb85dbfc9f843f06da3a7b2ceae58019b36))
* **clickhouse:** preserve partial ordering on plain final projections ([#1070](https://github.com/sqlstack-io/sqlbabel/issues/1070)) ([df697fc](https://github.com/sqlstack-io/sqlbabel/commit/df697fcbb0f0d45cacb7aece08ece515c8fc992b))

## [0.167.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.166.0...v0.167.0) (2026-12-28)


### Features

* **steps:** share calendar operations, formatted clocks and bounded H3 reads ([#1082](https://github.com/sqlstack-io/sqlbabel/issues/1082)) ([363128e](https://github.com/sqlstack-io/sqlbabel/commit/363128eaa62bd3b96810cee683d5188dfabbe423))

## [0.166.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.165.0...v0.166.0) (2026-12-27)


### Features

* **clickhouse:** write grouped queries, positional ordering and QUALIFY with checked casts ([#1068](https://github.com/sqlstack-io/sqlbabel/issues/1068)) ([456f814](https://github.com/sqlstack-io/sqlbabel/commit/456f81421c0ccce8fd68313d05a66fd3ecd870f7))

## [0.165.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.164.0...v0.165.0) (2026-12-27)


### Features

* **clickhouse:** preserve decimal precision and wide bits on open columns ([#1078](https://github.com/sqlstack-io/sqlbabel/issues/1078)) ([07e231d](https://github.com/sqlstack-io/sqlbabel/commit/07e231d246693ce0794459cc89b92b115a48d82c))
* **steps:** share explicit query NULL ordering across three writers ([#1083](https://github.com/sqlstack-io/sqlbabel/issues/1083)) ([b29d2aa](https://github.com/sqlstack-io/sqlbabel/commit/b29d2aad61c23fa8b312981572c44c3c5458b33b))


### Bug Fixes

* **routes:** apply the writer policy to reader-placed steps ([#1085](https://github.com/sqlstack-io/sqlbabel/issues/1085)) ([bccd82d](https://github.com/sqlstack-io/sqlbabel/commit/bccd82df7e8f3586c6853087e29b5dcc214668de))
* **steps:** keep decimal precision and scale separate across query scopes ([#1088](https://github.com/sqlstack-io/sqlbabel/issues/1088)) ([7c5a45d](https://github.com/sqlstack-io/sqlbabel/commit/7c5a45de8ad45b985f4e9a20bda80821329842d8))

## [0.164.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.163.0...v0.164.0) (2026-12-27)


### Features

* **python:** convert SQL function bodies with sqlbabel.convert_function ([#1075](https://github.com/sqlstack-io/sqlbabel/issues/1075)) ([07f56bc](https://github.com/sqlstack-io/sqlbabel/commit/07f56bca98369da444833c46e3ea00e93655e7a4))


### Bug Fixes

* **routes:** retain verified receipts across unrelated evidence changes ([#1079](https://github.com/sqlstack-io/sqlbabel/issues/1079)) ([b9bc894](https://github.com/sqlstack-io/sqlbabel/commit/b9bc89444c6ae997d0ada3a4bad6e704b22d11cf))
* **temporal:** widen AUTO date divisors and type BigQuery timestamp errors ([#1081](https://github.com/sqlstack-io/sqlbabel/issues/1081)) ([7cc1c22](https://github.com/sqlstack-io/sqlbabel/commit/7cc1c227fcbc7341ae15867604f7ea6025eedc2c))

## [0.163.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.162.1...v0.163.0) (2026-12-27)


### Features

* **steps:** share eleven guarded pair statistics across three writers ([#1067](https://github.com/sqlstack-io/sqlbabel/issues/1067)) ([43b3822](https://github.com/sqlstack-io/sqlbabel/commit/43b3822e77c7224aa9402eb9771f853bc0b25d6c))


### Bug Fixes

* **function:** name a table function's columns by their declared position ([#1077](https://github.com/sqlstack-io/sqlbabel/issues/1077)) ([be562fa](https://github.com/sqlstack-io/sqlbabel/commit/be562fa5b948e521f0fb498bf6ec280c8eaf3f2e))

## [0.162.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.162.0...v0.162.1) (2026-12-27)


### Bug Fixes

* **bigquery:** preserve FLOAT overflow around aggregate steps ([#1074](https://github.com/sqlstack-io/sqlbabel/issues/1074)) ([de1e48a](https://github.com/sqlstack-io/sqlbabel/commit/de1e48a94bf2187cd6390056b4b17a1ed644bedb))
* **evidence:** ignore guards quoted in ClickHouse execution context ([#1069](https://github.com/sqlstack-io/sqlbabel/issues/1069)) ([71f1961](https://github.com/sqlstack-io/sqlbabel/commit/71f196125345453d8534f8dec48b43971364f8c4))
* **snowflake:** omit grand totals over empty grouping inputs ([#1073](https://github.com/sqlstack-io/sqlbabel/issues/1073)) ([2a2571c](https://github.com/sqlstack-io/sqlbabel/commit/2a2571c99c700a23145e7a4b39dbbbd70de4a56c))

## [0.162.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.161.0...v0.162.0) (2026-12-27)


### Features

* **steps:** share typed arithmetic, casts and exact FLOAT sums across writers ([#1052](https://github.com/sqlstack-io/sqlbabel/issues/1052)) ([d553eed](https://github.com/sqlstack-io/sqlbabel/commit/d553eed30ed6431ef800745717dfde0c88cb8c2e))


### Bug Fixes

* **clickhouse:** keep fixture keys and count bounds out of open-input checks ([#1066](https://github.com/sqlstack-io/sqlbabel/issues/1066)) ([1a58dfe](https://github.com/sqlstack-io/sqlbabel/commit/1a58dfe6f79eec887afbd7aa6d5b8d90ca91c6b6))

## [0.161.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.160.0...v0.161.0) (2026-12-26)


### Features

* **conversion:** read aggregate and window results inside ClickHouse expressions ([#1055](https://github.com/sqlstack-io/sqlbabel/issues/1055)) ([3a1b339](https://github.com/sqlstack-io/sqlbabel/commit/3a1b339576d9e2147a14fe3962d769f140029eaf))
* **fensu:** freeze per-dialect emulation and compute translation efficiency metrics ([#1053](https://github.com/sqlstack-io/sqlbabel/issues/1053)) ([2db905f](https://github.com/sqlstack-io/sqlbabel/commit/2db905fc71eb665f50242a42e67807de38a53d44))
* **route:** report open-input credit in CI on every pull request ([#1057](https://github.com/sqlstack-io/sqlbabel/issues/1057)) ([706571b](https://github.com/sqlstack-io/sqlbabel/commit/706571b52057cc90ad40157c7669d7c18aa09e0a))


### Bug Fixes

* **bigquery:** prevent a panic on multibyte text in time zone offsets ([#1059](https://github.com/sqlstack-io/sqlbabel/issues/1059)) ([2164d82](https://github.com/sqlstack-io/sqlbabel/commit/2164d8277a41bafe9039e3d89e008558b00719a5))
* **census:** avoid a panic on Unicode names around table function references ([#1063](https://github.com/sqlstack-io/sqlbabel/issues/1063)) ([8906d13](https://github.com/sqlstack-io/sqlbabel/commit/8906d133509e535d3699e29dd8f4a426017184b7))
* **convert:** read PostgreSQL control entries such as \cA in regular expressions ([#1058](https://github.com/sqlstack-io/sqlbabel/issues/1058)) ([cf7bc8a](https://github.com/sqlstack-io/sqlbabel/commit/cf7bc8aaa37c6e26660a9f60c4f19ebc6c3b26ee))
* **databricks:** reject multibyte TABLESAMPLE units without panicking ([#1062](https://github.com/sqlstack-io/sqlbabel/issues/1062)) ([4e2cc3a](https://github.com/sqlstack-io/sqlbabel/commit/4e2cc3a9a1ea6ffb5513df714d12bbfacaeecd4e))
* **fensu:** check every reader and the full DuckDB writer tree for emulation ([#1065](https://github.com/sqlstack-io/sqlbabel/issues/1065)) ([9b345db](https://github.com/sqlstack-io/sqlbabel/commit/9b345db3d49843ddb3dc3d5dc458c7b3600d5112))
* **snowflake:** prevent a panic on multibyte text in timestamp offsets ([#1060](https://github.com/sqlstack-io/sqlbabel/issues/1060)) ([aa1ce24](https://github.com/sqlstack-io/sqlbabel/commit/aa1ce2470f44678368175ecf4ab546268e6dbe35))

## [0.160.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.159.0...v0.160.0) (2026-12-26)


### Features

* **convert:** write Databricks file formats, primary keys, upserts and stage settings for closed scripts ([#1043](https://github.com/sqlstack-io/sqlbabel/issues/1043)) ([ff62f55](https://github.com/sqlstack-io/sqlbabel/commit/ff62f555233cbccf326bdedbb015d11f8dac8098))


### Bug Fixes

* **convert:** read BigQuery JSON path indexes only from arrays and digit keys only from objects ([#1054](https://github.com/sqlstack-io/sqlbabel/issues/1054)) ([0bdb374](https://github.com/sqlstack-io/sqlbabel/commit/0bdb3747b3410fc2df33034268becfd3d802f35e))


### Performance Improvements

* **syntax:** take a faithful call's memo entry instead of cloning it ([#1050](https://github.com/sqlstack-io/sqlbabel/issues/1050)) ([ad6c548](https://github.com/sqlstack-io/sqlbabel/commit/ad6c548f2a72ddc717c6a8c204ea262c9e85957c))

## [0.159.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.158.0...v0.159.0) (2026-12-26)


### Features

* **compatibility:** give the ClickHouse route closed setups ([#1046](https://github.com/sqlstack-io/sqlbabel/issues/1046)) ([57931ce](https://github.com/sqlstack-io/sqlbabel/commit/57931ce7b0a4ab6e0ea0e6eb9a5ffcd7bda40ed3))
* **convert:** read PostgreSQL regular expressions as patterns the regex crate and RE2 match alike ([#1047](https://github.com/sqlstack-io/sqlbabel/issues/1047)) ([527fd87](https://github.com/sqlstack-io/sqlbabel/commit/527fd870fb684d0b0d1ec0bfff5cd7caddc1f8d7))
* **coverage:** budget what each depth-probe analysis allocates ([#1049](https://github.com/sqlstack-io/sqlbabel/issues/1049)) ([f6f0390](https://github.com/sqlstack-io/sqlbabel/commit/f6f03909ebeded9c2d9bd45bfa600d27e621f932))


### Bug Fixes

* **compatibility:** refuse route records that disagree within one shard ([#1045](https://github.com/sqlstack-io/sqlbabel/issues/1045)) ([9ff8210](https://github.com/sqlstack-io/sqlbabel/commit/9ff821009ac6a22f16ae0ebdd42f3663b034bbc6))
* **semantics:** share each FROM source's query across narrowed scopes ([#1048](https://github.com/sqlstack-io/sqlbabel/issues/1048)) ([4b09262](https://github.com/sqlstack-io/sqlbabel/commit/4b09262affed04c141b98808ff3ffe30e845cb3d))

## [0.158.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.157.0...v0.158.0) (2026-12-26)


### Features

* **compatibility:** keep route observations and Databricks controls in content-addressed shards ([#1040](https://github.com/sqlstack-io/sqlbabel/issues/1040)) ([4f203f1](https://github.com/sqlstack-io/sqlbabel/commit/4f203f1b3526624ed432332eab62c006a54dae55))

## [0.157.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.156.0...v0.157.0) (2026-12-26)


### Features

* **clickhouse:** convert DECIMALs up to 38 digits and nanosecond timestamps ([#1035](https://github.com/sqlstack-io/sqlbabel/issues/1035)) ([8b3d891](https://github.com/sqlstack-io/sqlbabel/commit/8b3d89159e0f9381867683916a8c571ffd081449))
* **steps:** mark Databricks step sites in unproven type classes as unverified ([#1038](https://github.com/sqlstack-io/sqlbabel/issues/1038)) ([2401928](https://github.com/sqlstack-io/sqlbabel/commit/2401928823dba40067eba1773cffced850496cfa))


### Bug Fixes

* **syntax:** read FROM values AS v as the table values on Databricks and BigQuery ([#1041](https://github.com/sqlstack-io/sqlbabel/issues/1041)) ([2872f38](https://github.com/sqlstack-io/sqlbabel/commit/2872f386009c68018883eca46dbb5d900ea63931))

## [0.156.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.155.0...v0.156.0) (2026-12-26)


### Features

* **compatibility:** compare multi-key objects whose keys are sorted ([#1037](https://github.com/sqlstack-io/sqlbabel/issues/1037)) ([9a54872](https://github.com/sqlstack-io/sqlbabel/commit/9a54872a0164e0f33dc0ecd426f93172c8ebb875))
* **steps:** prove NUMBER arithmetic by type class and lower it on Databricks ([#1028](https://github.com/sqlstack-io/sqlbabel/issues/1028)) ([9309cdc](https://github.com/sqlstack-io/sqlbabel/commit/9309cdc20b9d8829dbace815ba92047a3cd6f427))


### Bug Fixes

* **syntax:** read Snowflake FROM only o as the table only, not table o under ONLY ([#1033](https://github.com/sqlstack-io/sqlbabel/issues/1033)) ([037ba79](https://github.com/sqlstack-io/sqlbabel/commit/037ba799f3086d16b71f000acf9d74d25587efda))

## [0.155.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.154.0...v0.155.0) (2026-12-25)


### Features

* **compatibility:** index the Snowflake to ClickHouse route ([#1026](https://github.com/sqlstack-io/sqlbabel/issues/1026)) ([eb5d9b8](https://github.com/sqlstack-io/sqlbabel/commit/eb5d9b80c57c0fe07500a5b3ea49461a9ed97dd5))

## [0.154.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.153.0...v0.154.0) (2026-12-25)


### Features

* **parse:** decide which words a relation name must quote in each dialect ([#1031](https://github.com/sqlstack-io/sqlbabel/issues/1031)) ([ee2f12a](https://github.com/sqlstack-io/sqlbabel/commit/ee2f12a43f9d8cb0d9c7af470531883339d6ae2c))

## [0.153.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.152.0...v0.153.0) (2026-12-25)


### Features

* **steps:** lower VARIANT ::VARCHAR as snowflake.variant_text on ClickHouse and BigQuery ([#1025](https://github.com/sqlstack-io/sqlbabel/issues/1025)) ([2c29ff5](https://github.com/sqlstack-io/sqlbabel/commit/2c29ff50224a2e7a813a1e3651d94d81c9127fbc))


### Bug Fixes

* **clickhouse:** order NaN above every DOUBLE in min and max ([#1027](https://github.com/sqlstack-io/sqlbabel/issues/1027)) ([d787b44](https://github.com/sqlstack-io/sqlbabel/commit/d787b44b8374ad88744ac55069e9882cb752d7b4))

## [0.152.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.151.0...v0.152.0) (2026-12-25)


### Features

* **steps:** prove and lower VARIANT result columns as snowflake.json_output ([#1022](https://github.com/sqlstack-io/sqlbabel/issues/1022)) ([520f0b6](https://github.com/sqlstack-io/sqlbabel/commit/520f0b6f1e78843a9b09622d54dcfb4287e10658))

## [0.151.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.150.0...v0.151.0) (2026-12-25)


### Features

* **compatibility:** credit the Databricks route for cases whose reader lowers named steps ([#1021](https://github.com/sqlstack-io/sqlbabel/issues/1021)) ([cf315b0](https://github.com/sqlstack-io/sqlbabel/commit/cf315b094a1a40edb6662d582be768e5b5e47eb2))

## [0.150.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.149.1...v0.150.0) (2026-12-25)


### Features

* **steps:** prove ARRAY_CONTAINS with guard rows on ClickHouse, Databricks and BigQuery ([#1017](https://github.com/sqlstack-io/sqlbabel/issues/1017)) ([83962e4](https://github.com/sqlstack-io/sqlbabel/commit/83962e427bca2830fc4036a33631e0510a243d49))

## [0.149.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.149.0...v0.149.1) (2026-12-25)


### Bug Fixes

* **blocks:** keep raise IDs stable across conversions that mark step sites ([#1018](https://github.com/sqlstack-io/sqlbabel/issues/1018)) ([80022c0](https://github.com/sqlstack-io/sqlbabel/commit/80022c0560782dee126bbca4fe800a3cae54c2b8))

## [0.149.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.148.0...v0.149.0) (2026-12-24)


### Features

* **steps:** prove and lower ARRAY_SIZE on Databricks and BigQuery ([#1015](https://github.com/sqlstack-io/sqlbabel/issues/1015)) ([067e694](https://github.com/sqlstack-io/sqlbabel/commit/067e694ed7efc3b14947ab6a43dca868d8ed1733))

## [0.148.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.147.0...v0.148.0) (2026-12-24)


### Features

* **steps:** prove named steps per writer, starting with ARRAY_SIZE on ClickHouse ([#1012](https://github.com/sqlstack-io/sqlbabel/issues/1012)) ([98da90d](https://github.com/sqlstack-io/sqlbabel/commit/98da90dae3e9b36999308935944c7c418e335765))
* translate named reader steps, checked maps and NUMBER text to Databricks ([#1003](https://github.com/sqlstack-io/sqlbabel/issues/1003)) ([f4d8aad](https://github.com/sqlstack-io/sqlbabel/commit/f4d8aada73162ec923b2b551a90c39f224feebcc))


### Bug Fixes

* **ci:** rerun the head's failed metadata check after an approval ([#1013](https://github.com/sqlstack-io/sqlbabel/issues/1013)) ([4939608](https://github.com/sqlstack-io/sqlbabel/commit/4939608ae6a68532c3c113b4fd9fd7a542ab6d0f))

## [0.147.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.146.0...v0.147.0) (2026-12-24)


### Features

* **duckdb:** convert DuckDB casts, types, calendar parts, intervals and rows to ClickHouse ([#1008](https://github.com/sqlstack-io/sqlbabel/issues/1008)) ([719f5cf](https://github.com/sqlstack-io/sqlbabel/commit/719f5cf19116add155b1c2265a244f0dfa1035b3))
* **steps:** add named steps, step proofs and the protected-change gate ([#1010](https://github.com/sqlstack-io/sqlbabel/issues/1010)) ([f5bfd0c](https://github.com/sqlstack-io/sqlbabel/commit/f5bfd0cfe85ce0fdcd9cb8faaabc3575a1820286))

## [0.146.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.145.0...v0.146.0) (2026-12-24)


### Features

* **duckdb:** convert DuckDB special DOUBLE inputs and lambdas to ClickHouse ([#1005](https://github.com/sqlstack-io/sqlbabel/issues/1005)) ([c11efc2](https://github.com/sqlstack-io/sqlbabel/commit/c11efc2ea478791064e0294b25a7f517cc7c9c5e))
* read a standalone data type in each dialect ([#1007](https://github.com/sqlstack-io/sqlbabel/issues/1007)) ([cf1bde1](https://github.com/sqlstack-io/sqlbabel/commit/cf1bde1eab7b2a1115039a1091f8e6a40f811013))

## [0.145.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.144.0...v0.145.0) (2026-12-24)


### Features

* **duckdb:** convert DuckDB JSON reads to ClickHouse ([#999](https://github.com/sqlstack-io/sqlbabel/issues/999)) ([41b12d8](https://github.com/sqlstack-io/sqlbabel/commit/41b12d8361d44c8bdd12fe3b42c464f4d1316310))
* translate closed SELECT parses, spatial constructors, H3 reads and guarded patterns to Databricks ([#993](https://github.com/sqlstack-io/sqlbabel/issues/993)) ([58c5447](https://github.com/sqlstack-io/sqlbabel/commit/58c544715c1fcd3c8d484b29e4905e8765b360a6))


### Bug Fixes

* **semantics:** read an aliased join group's columns from every member ([#1002](https://github.com/sqlstack-io/sqlbabel/issues/1002)) ([058f2c8](https://github.com/sqlstack-io/sqlbabel/commit/058f2c8f7776bda6153785509c4ad649e25f756d))

## [0.144.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.143.0...v0.144.0) (2026-12-24)


### Features

* **duckdb:** convert DuckDB numeric and list functions to ClickHouse ([#996](https://github.com/sqlstack-io/sqlbabel/issues/996)) ([e1369c7](https://github.com/sqlstack-io/sqlbabel/commit/e1369c7767d05a59f5c0387ad84a443736c31c7b))


### Bug Fixes

* keep the quoted mark and qualified name on aggregate calls ([#995](https://github.com/sqlstack-io/sqlbabel/issues/995)) ([e7f3b21](https://github.com/sqlstack-io/sqlbabel/commit/e7f3b2169a2975e1ff60ce30eb139feb6445d69b))

## [0.143.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.142.0...v0.143.0) (2026-12-23)


### Features

* convert DuckDB text functions and operators to ClickHouse ([#994](https://github.com/sqlstack-io/sqlbabel/issues/994)) ([e339c4d](https://github.com/sqlstack-io/sqlbabel/commit/e339c4d65b6b5e6ae58797a3d50ea299313eaea2))

## [0.142.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.141.0...v0.142.0) (2026-12-23)


### Features

* convert DuckDB aggregates and window functions to ClickHouse ([#992](https://github.com/sqlstack-io/sqlbabel/issues/992)) ([6d011cc](https://github.com/sqlstack-io/sqlbabel/commit/6d011ccbc0117dde891815bd7c4fe573c9a3786d))


### Bug Fixes

* **snowflake:** raise for hexadecimal FLOAT text and read digitless number text as zero ([#990](https://github.com/sqlstack-io/sqlbabel/issues/990)) ([886d1b5](https://github.com/sqlstack-io/sqlbabel/commit/886d1b5af7f8ac0b5586411f29c302974d64f193))

## [0.141.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.140.0...v0.141.0) (2026-12-23)


### Features

* convert DuckDB dates, timestamps and intervals to ClickHouse ([#989](https://github.com/sqlstack-io/sqlbabel/issues/989)) ([8cb6bd9](https://github.com/sqlstack-io/sqlbabel/commit/8cb6bd993896d5e809fc45e16cab4016a398b09b))

## [0.140.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.139.0...v0.140.0) (2026-12-23)


### Features

* credit route cases where both engines raise the same data exception ([#987](https://github.com/sqlstack-io/sqlbabel/issues/987)) ([5facf00](https://github.com/sqlstack-io/sqlbabel/commit/5facf006adbdb5f9ec9c538b8d044b18686eea2c))

## [0.139.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.138.0...v0.139.0) (2026-12-23)


### Features

* convert DuckDB effects, tuples, structs, maps and JSON paths to ClickHouse ([#983](https://github.com/sqlstack-io/sqlbabel/issues/983)) ([0b38c52](https://github.com/sqlstack-io/sqlbabel/commit/0b38c524b7387ca2dcbdff751683aca12bc54ad2))
* convert DuckDB schema changes, views and comments to ClickHouse and name the rest ([#986](https://github.com/sqlstack-io/sqlbabel/issues/986)) ([2f8e08b](https://github.com/sqlstack-io/sqlbabel/commit/2f8e08b1facc9e0b380c371775455174221c7980))
* expose each dialect's value keywords on its profile ([#984](https://github.com/sqlstack-io/sqlbabel/issues/984)) ([0c66baa](https://github.com/sqlstack-io/sqlbabel/commit/0c66baae560973602fb68d3a7fd57c02898ad68c))
* translate Databricks state changes, catalogue comments and staged files ([#978](https://github.com/sqlstack-io/sqlbabel/issues/978)) ([29fa573](https://github.com/sqlstack-io/sqlbabel/commit/29fa5736930a3ad4345242ffeae79bcab160844c))


### Bug Fixes

* read names that SELECT outputs shadow as each engine does ([#979](https://github.com/sqlstack-io/sqlbabel/issues/979)) ([366679c](https://github.com/sqlstack-io/sqlbabel/commit/366679cb6e8bebcba48f6e932e8a7daa6faa1894))

## [0.138.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.137.0...v0.138.0) (2026-12-23)


### Features

* convert relational DuckDB queries to ClickHouse ([#981](https://github.com/sqlstack-io/sqlbabel/issues/981)) ([434c0bb](https://github.com/sqlstack-io/sqlbabel/commit/434c0bb940bb886c819f6f3a0b3f601e3b77dd73))

## [0.137.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.136.0...v0.137.0) (2026-12-22)


### Features

* convert typed DuckDB scalars to ClickHouse ([#977](https://github.com/sqlstack-io/sqlbabel/issues/977)) ([7c830d5](https://github.com/sqlstack-io/sqlbabel/commit/7c830d5f813de706a1a3fe1eb7df0e5a2f285219))

## [0.136.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.135.0...v0.136.0) (2026-12-22)


### Features

* convert typed DuckDB projections and counts to ClickHouse ([#975](https://github.com/sqlstack-io/sqlbabel/issues/975)) ([56f911f](https://github.com/sqlstack-io/sqlbabel/commit/56f911fdf5b88024d37ed90d1a01c60ec8e6f3e7))
* translate bounded Databricks projections and spatial measurements ([#973](https://github.com/sqlstack-io/sqlbabel/issues/973)) ([6342bd3](https://github.com/sqlstack-io/sqlbabel/commit/6342bd3044f9afb3d1522fab0c959814cc71fa92))

## [0.135.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.134.0...v0.135.0) (2026-12-22)


### Features

* **clickhouse:** convert guarded queries to DuckDB from the CLI and Python ([#972](https://github.com/sqlstack-io/sqlbabel/issues/972)) ([2b31687](https://github.com/sqlstack-io/sqlbabel/commit/2b31687af9b57fe1d314a0b64dc56ae07fdd5623))

## [0.134.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.133.0...v0.134.0) (2026-12-22)


### Features

* **clickhouse:** parse structured types and verify 865 more syntax forms ([#970](https://github.com/sqlstack-io/sqlbabel/issues/970)) ([c42f755](https://github.com/sqlstack-io/sqlbabel/commit/c42f755735cec139f444165ba020e3c8c5ce3ed7))

## [0.133.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.132.1...v0.133.0) (2026-12-22)


### Features

* translate closed Databricks inputs and verify Snowflake route results ([#968](https://github.com/sqlstack-io/sqlbabel/issues/968)) ([81bd0da](https://github.com/sqlstack-io/sqlbabel/commit/81bd0da4ec510458d197c34b5251e72aa7b03e4f))

## [0.132.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.132.0...v0.132.1) (2026-12-22)


### Bug Fixes

* preserve quoted DuckDB column names in declared queries ([#964](https://github.com/sqlstack-io/sqlbabel/issues/964)) ([75bf31a](https://github.com/sqlstack-io/sqlbabel/commit/75bf31a1a65560c14fe1aa40f07c84ad89b58af7))
* **python:** install NumPy for DuckDB function registration with the runtime extra ([#965](https://github.com/sqlstack-io/sqlbabel/issues/965)) ([fdfc1de](https://github.com/sqlstack-io/sqlbabel/commit/fdfc1dea6511c8908e519b6645614b709effda11))

## [0.132.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.131.0...v0.132.0) (2026-12-22)


### Features

* shared tokens for BigQuery, Databricks, ClickHouse and SQL Server ([#961](https://github.com/sqlstack-io/sqlbabel/issues/961)) ([7efe417](https://github.com/sqlstack-io/sqlbabel/commit/7efe417c8fcd06da3ddba75045abf2c8a3ed3763))

## [0.131.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.130.0...v0.131.0) (2026-12-22)


### Features

* package the SQLBabel crates for crates.io, with publishing off ([#941](https://github.com/sqlstack-io/sqlbabel/issues/941)) ([163c200](https://github.com/sqlstack-io/sqlbabel/commit/163c2004f9185e2139b2cbc869a9cb3a57805a6b))
* translate catalogue and refreshed snapshot reads to Databricks ([#960](https://github.com/sqlstack-io/sqlbabel/issues/960)) ([d6b64bb](https://github.com/sqlstack-io/sqlbabel/commit/d6b64bbd3a33749f1e9ed34b18f6e545e57f7f9a))
* translate checked JSON types, projections and array operations to Databricks ([#956](https://github.com/sqlstack-io/sqlbabel/issues/956)) ([b97058b](https://github.com/sqlstack-io/sqlbabel/commit/b97058b8921157f99f270359558d0aad68c2c277))
* translate closed VARIANT writers and computed lookups to Databricks ([#962](https://github.com/sqlstack-io/sqlbabel/issues/962)) ([043308b](https://github.com/sqlstack-io/sqlbabel/commit/043308b74eccaf90bb58e64e36b612f165247744))
* translate guarded window, division and calendar quotients to Databricks ([#952](https://github.com/sqlstack-io/sqlbabel/issues/952)) ([558f7e0](https://github.com/sqlstack-io/sqlbabel/commit/558f7e0cd9b5fd2c582fa622947575ccf17e9809))
* translate ordered reads of closed database and schema snapshots to Databricks ([#957](https://github.com/sqlstack-io/sqlbabel/issues/957)) ([a8f097b](https://github.com/sqlstack-io/sqlbabel/commit/a8f097bdef2b72b4df1db5ac4fe182cc1c677bf2))
* translate Snowflake staged queries, XML and guarded scalar expressions ([#954](https://github.com/sqlstack-io/sqlbabel/issues/954)) ([5d766eb](https://github.com/sqlstack-io/sqlbabel/commit/5d766eb7517c06bec6ae37d807f9de7c2e2ed2e0))

## [0.130.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.129.0...v0.130.0) (2026-12-21)


### Features

* bind typed VALUES columns in Databricks input CTEs ([#950](https://github.com/sqlstack-io/sqlbabel/issues/950)) ([66e0473](https://github.com/sqlstack-io/sqlbabel/commit/66e0473b513aac85208747e014b61d8f014d722c))
* translate guarded decimal variance and standard deviation to Databricks ([#946](https://github.com/sqlstack-io/sqlbabel/issues/946)) ([9d8c3ca](https://github.com/sqlstack-io/sqlbabel/commit/9d8c3ca8affca600a2932928d419aba612662a41))
* translate Snowflake namespace reads, qualified intervals and decimal expressions ([#949](https://github.com/sqlstack-io/sqlbabel/issues/949)) ([52c0164](https://github.com/sqlstack-io/sqlbabel/commit/52c0164d22c42ff9961fe20b7e6aa5e65149210b))

## [0.129.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.128.0...v0.129.0) (2026-12-21)


### Features

* **snowflake:** replay staged rows, routines and namespace changes ([#938](https://github.com/sqlstack-io/sqlbabel/issues/938)) ([1a0e769](https://github.com/sqlstack-io/sqlbabel/commit/1a0e769c0c09b5b2e58f96bf2a2d24f4e0ce6625))


### Bug Fixes

* **databricks:** preserve similarity guards and report paired route observations ([#942](https://github.com/sqlstack-io/sqlbabel/issues/942)) ([9797353](https://github.com/sqlstack-io/sqlbabel/commit/979735326c84704cb975fe509492165d9f0e9194))

## [0.128.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.127.0...v0.128.0) (2026-12-21)


### Features

* convert between supported dialects in one call through DuckDB ([#939](https://github.com/sqlstack-io/sqlbabel/issues/939)) ([a4bd379](https://github.com/sqlstack-io/sqlbabel/commit/a4bd37937ad5085f7859b9f45b1d247bc312e66c))
* **databricks:** translate guarded cell indexes, clocks and sample statistics ([#928](https://github.com/sqlstack-io/sqlbabel/issues/928)) ([3ee65ae](https://github.com/sqlstack-io/sqlbabel/commit/3ee65ae422ec8764f1434eda95ef4190d3ea9e71))


### Bug Fixes

* **bigquery:** preserve shadowed inputs in sort and window expressions ([#934](https://github.com/sqlstack-io/sqlbabel/issues/934)) ([730dad9](https://github.com/sqlstack-io/sqlbabel/commit/730dad9b3a228d7e0c57a34c31a95535cba4590f))
* link DuckDB 2.0.1 ([#911](https://github.com/sqlstack-io/sqlbabel/issues/911)) ([2806bb7](https://github.com/sqlstack-io/sqlbabel/commit/2806bb7cbb28de37e22e4bcffffca2d1602a25fc))
* **snowflake:** preserve variance cancellation with all differences allowed ([#933](https://github.com/sqlstack-io/sqlbabel/issues/933)) ([66affd3](https://github.com/sqlstack-io/sqlbabel/commit/66affd336d2718185f4d797eb389a46c34dbca75))

## [0.127.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.126.0...v0.127.0) (2026-12-21)


### Features

* **databricks:** preserve decimal values in discrete ranks and text ([#926](https://github.com/sqlstack-io/sqlbabel/issues/926)) ([d5a8407](https://github.com/sqlstack-io/sqlbabel/commit/d5a8407f0fd04b83117c74040007ed031a55b740))


### Bug Fixes

* **databricks:** read required journal settings individually ([#925](https://github.com/sqlstack-io/sqlbabel/issues/925)) ([e5a6f53](https://github.com/sqlstack-io/sqlbabel/commit/e5a6f532d838a6f38a109b013d81937f2e5ba3d4))

## [0.126.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.125.0...v0.126.0) (2026-12-21)


### Features

* **databricks:** preserve guarded percentiles and exact set comparisons ([#922](https://github.com/sqlstack-io/sqlbabel/issues/922)) ([45119c6](https://github.com/sqlstack-io/sqlbabel/commit/45119c6b8f3c16840974856ce61e9359e120899e))
* **databricks:** preserve sample order and rounding in statistical metrics ([#920](https://github.com/sqlstack-io/sqlbabel/issues/920)) ([2177cf2](https://github.com/sqlstack-io/sqlbabel/commit/2177cf20c5e930fe2dd5ff9b15b1ba5cad5f5487))

## [0.125.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.124.0...v0.125.0) (2026-12-20)


### Features

* **databricks:** preserve duplicate groups, quartile fences and format checks ([#918](https://github.com/sqlstack-io/sqlbabel/issues/918)) ([80f2263](https://github.com/sqlstack-io/sqlbabel/commit/80f2263c9ef4168b491ab7d919ef96e37f52e4a3))

## [0.124.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.123.0...v0.124.0) (2026-12-20)


### Features

* **databricks:** translate closed metrics and preserve text positions ([#916](https://github.com/sqlstack-io/sqlbabel/issues/916)) ([060602f](https://github.com/sqlstack-io/sqlbabel/commit/060602fe42058150f0510b1d332e5f1944853e6f))
* **snowflake:** resolve grouped aliases in ORDER BY and verify scoped reads ([#914](https://github.com/sqlstack-io/sqlbabel/issues/914)) ([e7f18ab](https://github.com/sqlstack-io/sqlbabel/commit/e7f18ab3f72a76fcf737427fa415242b96bd763f))

## [0.123.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.122.0...v0.123.0) (2026-12-20)


### Features

* **databricks:** preserve guarded quotients, text transforms and calendar boundaries ([#909](https://github.com/sqlstack-io/sqlbabel/issues/909)) ([fbed085](https://github.com/sqlstack-io/sqlbabel/commit/fbed0852c56f9d0b3c3ba2d90d53bb7bed2becfd))
* **snowflake:** preserve typed values, spatial counts and guarded aggregates ([#910](https://github.com/sqlstack-io/sqlbabel/issues/910)) ([11cd791](https://github.com/sqlstack-io/sqlbabel/commit/11cd791ea52e5300a9d61127ef74801ad5cf1b73))

## [0.122.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.121.0...v0.122.0) (2026-12-20)


### Features

* **databricks:** preserve guarded expressions, date pairs and grouped results ([#906](https://github.com/sqlstack-io/sqlbabel/issues/906)) ([359afe0](https://github.com/sqlstack-io/sqlbabel/commit/359afe034322f6517c1357cfd23fd0e91550d45a))
* **databricks:** preserve guarded pair statistics and encoded values ([#907](https://github.com/sqlstack-io/sqlbabel/issues/907)) ([b4328e3](https://github.com/sqlstack-io/sqlbabel/commit/b4328e3aed090a17fa9ed9f72e1681cc4810fe3d))
* **snowflake:** handle wide divisors, ordered percentiles and informational keys ([#905](https://github.com/sqlstack-io/sqlbabel/issues/905)) ([8e2d879](https://github.com/sqlstack-io/sqlbabel/commit/8e2d879c760dc2245b3a96ae5c35daa5c20479a5))
* **snowflake:** replay closed lifecycle, staged file and dynamic table scripts ([#900](https://github.com/sqlstack-io/sqlbabel/issues/900)) ([58fddba](https://github.com/sqlstack-io/sqlbabel/commit/58fddba70068ab85b061fb9cb156c8dc7f674afd))

## [0.121.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.120.0...v0.121.0) (2026-12-20)


### Features

* **bigquery:** name result precision changes and preserve grouped counts ([#901](https://github.com/sqlstack-io/sqlbabel/issues/901)) ([bd8bd90](https://github.com/sqlstack-io/sqlbabel/commit/bd8bd90c98667e68c3d82f21333d6d7747a99c9e))
* **databricks:** preserve nanosecond and mixed decimal comparisons ([#899](https://github.com/sqlstack-io/sqlbabel/issues/899)) ([e58b465](https://github.com/sqlstack-io/sqlbabel/commit/e58b465a93ddcda2b09d4d0bfac0cc5c1b7c93fd))
* **snowflake:** convert closed sessions, staged inputs and model reads ([#894](https://github.com/sqlstack-io/sqlbabel/issues/894)) ([8929561](https://github.com/sqlstack-io/sqlbabel/commit/892956173819a141e6edaa8ab5f729670c1488c0))


### Bug Fixes

* declare Rust 1.95 and verify the minimum toolchain in CI ([#902](https://github.com/sqlstack-io/sqlbabel/issues/902)) ([b586368](https://github.com/sqlstack-io/sqlbabel/commit/b58636851ff980e0f373127eb8cd906975516405))

## [0.120.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.119.0...v0.120.0) (2026-12-20)


### Features

* **bigquery:** fold bounded whole constants in wide decimal casts ([#891](https://github.com/sqlstack-io/sqlbabel/issues/891)) ([a113d6d](https://github.com/sqlstack-io/sqlbabel/commit/a113d6dfb4163716d843aaffc6404410de22661b))
* **databricks:** preserve leading case and dot flags in full regex matches ([#890](https://github.com/sqlstack-io/sqlbabel/issues/890)) ([33fe42e](https://github.com/sqlstack-io/sqlbabel/commit/33fe42e9843e1197979cdb22bc75d57a28b3f696))
* **duckdb:** convert full partition windows, ratios and decimal medians ([#884](https://github.com/sqlstack-io/sqlbabel/issues/884)) ([555df81](https://github.com/sqlstack-io/sqlbabel/commit/555df81962572ccbd93143ae95768c606e3eb0e6))
* **snowflake:** preserve scalar and clock precision and aggregate vectors ([#882](https://github.com/sqlstack-io/sqlbabel/issues/882)) ([bb6e4a1](https://github.com/sqlstack-io/sqlbabel/commit/bb6e4a1344eb280423fd62208a3e06b030d2879c))


### Bug Fixes

* **bigquery:** use SQLBabel job IDs and mask both prefixes ([#892](https://github.com/sqlstack-io/sqlbabel/issues/892)) ([8b654af](https://github.com/sqlstack-io/sqlbabel/commit/8b654afa33364de91b629a9843a2b4d94f346dd8))
* **snowflake:** point reserved-word errors at the word and suggest quoting it ([#893](https://github.com/sqlstack-io/sqlbabel/issues/893)) ([d47d215](https://github.com/sqlstack-io/sqlbabel/commit/d47d21537b4909f23599e69d112ced1868307734))

## [0.119.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.118.0...v0.119.0) (2026-12-20)


### Features

* **databricks:** bound decimal counts by distinct fixture keys ([#873](https://github.com/sqlstack-io/sqlbabel/issues/873)) ([0dec372](https://github.com/sqlstack-io/sqlbabel/commit/0dec37290da6db911928ca6278f8b582db8aaa35))
* **duckdb:** convert joins and grouped metrics over declared tables ([#881](https://github.com/sqlstack-io/sqlbabel/issues/881)) ([159782e](https://github.com/sqlstack-io/sqlbabel/commit/159782e83dbf5ff090b22107769db62d87816d67))
* preserve wide decimal literals in direct Databricks double casts ([#885](https://github.com/sqlstack-io/sqlbabel/issues/885)) ([62e82af](https://github.com/sqlstack-io/sqlbabel/commit/62e82afe3ee2ba7d8277dfbd756835293639c9d2))
* **snowflake:** compare array slots, order variants and read lenient JSON ([#879](https://github.com/sqlstack-io/sqlbabel/issues/879)) ([f6d206b](https://github.com/sqlstack-io/sqlbabel/commit/f6d206b5c77d5b08b793ba52ccc051b5660e7cef))


### Bug Fixes

* **bigquery:** distinguish aggregate operands from result aliases ([#888](https://github.com/sqlstack-io/sqlbabel/issues/888)) ([3d9bcc5](https://github.com/sqlstack-io/sqlbabel/commit/3d9bcc574af2d8e7ab5e7e0dd8c9b08b0e76808f))
* **snowflake:** reject decimal modifiers before they wrap ([#878](https://github.com/sqlstack-io/sqlbabel/issues/878)) ([87d9548](https://github.com/sqlstack-io/sqlbabel/commit/87d95486ff7c4b72edf6cdb9890a7734301df4e2))

## [0.118.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.117.0...v0.118.0) (2026-12-19)


### Features

* **bigquery:** preserve decimal fixture replacements and result names ([#872](https://github.com/sqlstack-io/sqlbabel/issues/872)) ([7f5c785](https://github.com/sqlstack-io/sqlbabel/commit/7f5c78571ea082d968ad6d352641a9ac2d9703d4))
* **databricks:** convert bounded clock fields and nested text mappings ([#870](https://github.com/sqlstack-io/sqlbabel/issues/870)) ([385ad77](https://github.com/sqlstack-io/sqlbabel/commit/385ad77e7a84de417d027a86fac80ab835963bb1))
* **databricks:** convert bounded DuckDB windows, casts and list expressions ([#869](https://github.com/sqlstack-io/sqlbabel/issues/869)) ([c6be1d6](https://github.com/sqlstack-io/sqlbabel/commit/c6be1d6e97c60dfe95f80820132b1353b3d8e787))
* **snowflake:** convert local routines, snapshots and stage transfers ([#865](https://github.com/sqlstack-io/sqlbabel/issues/865)) ([918cb5e](https://github.com/sqlstack-io/sqlbabel/commit/918cb5ec6d1f9848070301d4b8f79c843a9812b4))


### Bug Fixes

* **compatibility:** distinguish Snowflake lifecycle observations from conversions ([#875](https://github.com/sqlstack-io/sqlbabel/issues/875)) ([0086b94](https://github.com/sqlstack-io/sqlbabel/commit/0086b943dabbb81568883f2bb1d26216b3e80e50))
* **duckdb:** round double text ties to even and refuse invalid decimal modifiers ([#877](https://github.com/sqlstack-io/sqlbabel/issues/877)) ([8481036](https://github.com/sqlstack-io/sqlbabel/commit/8481036f19f840bb7cd5722c9f2aea7378fc66e9))

## [0.117.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.116.0...v0.117.0) (2026-12-19)


### Features

* **databricks:** convert positional DuckDB rows and qualified expressions ([#867](https://github.com/sqlstack-io/sqlbabel/issues/867)) ([722353d](https://github.com/sqlstack-io/sqlbabel/commit/722353d887357d46c3f24b81c5d865b3823f38cc))
* **snowflake:** convert isolated transient database and schema scripts ([#861](https://github.com/sqlstack-io/sqlbabel/issues/861)) ([d023d13](https://github.com/sqlstack-io/sqlbabel/commit/d023d13c9dfd827803ad1de130ae20a81320c7d9))


### Bug Fixes

* **semantics:** accept an unqualified GROUP BY key that only a source with unknown columns can hold ([#868](https://github.com/sqlstack-io/sqlbabel/issues/868)) ([08d798b](https://github.com/sqlstack-io/sqlbabel/commit/08d798b4fcc00306d4c1deabb76595f6d22c8512))

## [0.116.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.115.0...v0.116.0) (2026-12-19)


### Features

* **databricks:** translate DuckDB functions and preserve interval fields and digest digits ([#864](https://github.com/sqlstack-io/sqlbabel/issues/864)) ([a161032](https://github.com/sqlstack-io/sqlbabel/commit/a161032ae5f053d3ec8d4d5ef7e93ac938a6b96a))

## [0.115.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.114.0...v0.115.0) (2026-12-19)


### Features

* **databricks:** verify DuckDB writes, schema changes and session effects ([#857](https://github.com/sqlstack-io/sqlbabel/issues/857)) ([41c3189](https://github.com/sqlstack-io/sqlbabel/commit/41c3189235a437e734308e7222c8c058080aa488))
* **snowflake:** convert local writes, ordered sequences and session assignments ([#859](https://github.com/sqlstack-io/sqlbabel/issues/859)) ([37ae3fc](https://github.com/sqlstack-io/sqlbabel/commit/37ae3fc67cac7a7884a8dbe896d201cb26191426))

## [0.114.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.113.0...v0.114.0) (2026-12-19)


### Features

* **snowflake:** convert closed SELECT flows through typed common tables ([#855](https://github.com/sqlstack-io/sqlbabel/issues/855)) ([b27ccf7](https://github.com/sqlstack-io/sqlbabel/commit/b27ccf7f464356f74a268b81dd0a9475fc5df6c6))

## [0.113.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.112.0...v0.113.0) (2026-12-19)


### Features

* **databricks:** preserve bounded clock results and closed DuckDB writes ([#851](https://github.com/sqlstack-io/sqlbabel/issues/851)) ([90aef65](https://github.com/sqlstack-io/sqlbabel/commit/90aef6557ec8c45bb0507ae605478dbcbefea450))
* **snowflake:** preserve local relation comments and verify table effects ([#852](https://github.com/sqlstack-io/sqlbabel/issues/852)) ([6c4b1a1](https://github.com/sqlstack-io/sqlbabel/commit/6c4b1a150118265fece2d762df17286b67894e4e))


### Bug Fixes

* **recorder:** preserve Snowflake flow results and expected UNSET errors ([#853](https://github.com/sqlstack-io/sqlbabel/issues/853)) ([b18f52c](https://github.com/sqlstack-io/sqlbabel/commit/b18f52c5ac7af5cee5e512e07d18f42456c78e20))
* **snowflake:** resolve numbered relations only inside flow steps ([#854](https://github.com/sqlstack-io/sqlbabel/issues/854)) ([3347214](https://github.com/sqlstack-io/sqlbabel/commit/3347214250d62da5764c55741a38919a4f620ce3))

## [0.112.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.111.0...v0.112.0) (2026-12-18)


### Features

* **databricks:** preserve DuckDB boundary values in direct results ([#840](https://github.com/sqlstack-io/sqlbabel/issues/840)) ([be7d30b](https://github.com/sqlstack-io/sqlbabel/commit/be7d30b0e8fdaeb67996b5fb4600182064235b61))
* **databricks:** translate direct DuckDB estimates, JSON rows and bounded collections ([#837](https://github.com/sqlstack-io/sqlbabel/issues/837)) ([e9df4fc](https://github.com/sqlstack-io/sqlbabel/commit/e9df4fc1ee029823d683bec6a78061b31aff1ff2))
* **snowflake:** translate grouped readers and load local effect recordings ([#847](https://github.com/sqlstack-io/sqlbabel/issues/847)) ([7d2d21d](https://github.com/sqlstack-io/sqlbabel/commit/7d2d21d410f9bd0069ddf4293c3fb560960c39dd))


### Bug Fixes

* **databricks:** check the effective literal collation before recording ([#848](https://github.com/sqlstack-io/sqlbabel/issues/848)) ([1b42f09](https://github.com/sqlstack-io/sqlbabel/commit/1b42f09a97e13924227ebcbeef8a4dab2e9362a8))
* **snowflake:** reject unquoted reserved words in identifier positions ([#849](https://github.com/sqlstack-io/sqlbabel/issues/849)) ([13360e5](https://github.com/sqlstack-io/sqlbabel/commit/13360e56ff2cdbbd1fe9c34db4f33a6bdac6dd58))

## [0.111.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.110.0...v0.111.0) (2026-12-18)


### Features

* **databricks:** preserve integer values by opt-in and isolate staged CSV imports ([#834](https://github.com/sqlstack-io/sqlbabel/issues/834)) ([e1e9d9a](https://github.com/sqlstack-io/sqlbabel/commit/e1e9d9afba171440a659383bc619f08f04c731bb))
* **snowflake:** preserve decimal precision in numeric readers and interpolation ([#841](https://github.com/sqlstack-io/sqlbabel/issues/841)) ([301f9c3](https://github.com/sqlstack-io/sqlbabel/commit/301f9c3ecdcffe07f455d7ce022ee5c838cda427))
* **snowflake:** track local table and view lifecycles in integer scripts ([#842](https://github.com/sqlstack-io/sqlbabel/issues/842)) ([bdb40df](https://github.com/sqlstack-io/sqlbabel/commit/bdb40dfc815763c500bd2109e53967ad454aac7f))


### Bug Fixes

* **databricks:** label receipts with the observed release and reject mixed comparisons ([#844](https://github.com/sqlstack-io/sqlbabel/issues/844)) ([76f080e](https://github.com/sqlstack-io/sqlbabel/commit/76f080e201cae5c6c67c1eda0ccd8b80874ae33d))
* **snowflake:** load local table clone and swap effect cases ([#845](https://github.com/sqlstack-io/sqlbabel/issues/845)) ([e75d72b](https://github.com/sqlstack-io/sqlbabel/commit/e75d72bbf7e3bec7d8208af3812dc91402efe1b8))

## [0.110.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.109.0...v0.110.0) (2026-12-18)


### Features

* preserve DuckDB script effects, numeric precision and ordered list operations ([#828](https://github.com/sqlstack-io/sqlbabel/issues/828)) ([fd325ef](https://github.com/sqlstack-io/sqlbabel/commit/fd325efa525fe63b387fe749a9eb444b3b841568))
* **snowflake:** read grouped estimates, collated text and vector arrays ([#838](https://github.com/sqlstack-io/sqlbabel/issues/838)) ([ae2eafb](https://github.com/sqlstack-io/sqlbabel/commit/ae2eafbbb75ab4cfbb15784167fac0d535e07e6a))

## [0.109.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.108.0...v0.109.0) (2026-12-18)


### Features

* **databricks:** translate DuckDB window sums, calendar shifts and scalar expressions ([#816](https://github.com/sqlstack-io/sqlbabel/issues/816)) ([c975705](https://github.com/sqlstack-io/sqlbabel/commit/c9757050793d0488842c1222f810a6c1e9103693))
* **snowflake:** evaluate spherical areas and correlated split rows ([#833](https://github.com/sqlstack-io/sqlbabel/issues/833)) ([3279ee1](https://github.com/sqlstack-io/sqlbabel/commit/3279ee14c1ce694deabeeddca4a4f67ddb019502))

## [0.108.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.107.0...v0.108.0) (2026-12-18)


### Features

* **databricks:** preserve DuckDB medians, moments and JSON group schemas ([#813](https://github.com/sqlstack-io/sqlbabel/issues/813)) ([c9cd330](https://github.com/sqlstack-io/sqlbabel/commit/c9cd33042eaf82e7ddaa650f24f6b2931d9a37bf))
* **snowflake:** preserve local clocks, parsed JSON types and array folds ([#822](https://github.com/sqlstack-io/sqlbabel/issues/822)) ([6204b5a](https://github.com/sqlstack-io/sqlbabel/commit/6204b5a23d792e92d1e5463de004a3af66c21920))
* **snowflake:** translate bounded H3 grid, cell and polygon operations ([#818](https://github.com/sqlstack-io/sqlbabel/issues/818)) ([46d4398](https://github.com/sqlstack-io/sqlbabel/commit/46d4398c845da452b8f251d609dd0527a85b3a5f))

## [0.107.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.106.0...v0.107.0) (2026-12-18)


### Features

* **databricks:** preserve typed DuckDB macro and enum updates ([#812](https://github.com/sqlstack-io/sqlbabel/issues/812)) ([a54cf06](https://github.com/sqlstack-io/sqlbabel/commit/a54cf06889829c8aa7cb88e6dd27a6f629244f23))
* **snowflake:** translate collection windows, structured constructors and fractional statistics ([#814](https://github.com/sqlstack-io/sqlbabel/issues/814)) ([cfa82d7](https://github.com/sqlstack-io/sqlbabel/commit/cfa82d708d559975fac9d66c9a6baef8a7f6152b))

## [0.106.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.105.0...v0.106.0) (2026-12-18)


### Features

* **databricks:** translate typed DuckDB file reads, mutations and schema changes ([#811](https://github.com/sqlstack-io/sqlbabel/issues/811)) ([a3e0aaa](https://github.com/sqlstack-io/sqlbabel/commit/a3e0aaa68c3f04a72662226e3654fc76977cf011))
* **snowflake:** preserve clock precision, JSON reads, subtotal masks and window ranks ([#809](https://github.com/sqlstack-io/sqlbabel/issues/809)) ([ff5a355](https://github.com/sqlstack-io/sqlbabel/commit/ff5a355aa950850670a4667db93087faaff47db9))

## [0.105.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.104.0...v0.105.0) (2026-12-17)


### Features

* **databricks:** preserve DuckDB nested values and typed projections ([#807](https://github.com/sqlstack-io/sqlbabel/issues/807)) ([8d3468b](https://github.com/sqlstack-io/sqlbabel/commit/8d3468bdb5c5035b12a6dd8c636ddaf0816345ed))
* **snowflake:** translate projections, ordered statistics and typed clock reads ([#805](https://github.com/sqlstack-io/sqlbabel/issues/805)) ([8ce56df](https://github.com/sqlstack-io/sqlbabel/commit/8ce56df9c5727564c8f2fa7102ff06c6166a81bd))

## [0.104.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.103.0...v0.104.0) (2026-12-17)


### Features

* **databricks:** translate DuckDB projections, joins and typed scalar expressions ([#800](https://github.com/sqlstack-io/sqlbabel/issues/800)) ([891cb9d](https://github.com/sqlstack-io/sqlbabel/commit/891cb9dfd730a35168636ecb964a4bf772c55d1a))
* **snowflake:** preserve typed variant keys and translate row patterns ([#801](https://github.com/sqlstack-io/sqlbabel/issues/801)) ([2643e73](https://github.com/sqlstack-io/sqlbabel/commit/2643e73ff29a0c34abbbed26dbdf1c81865734f9))

## [0.103.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.102.0...v0.103.0) (2026-12-17)


### Features

* **databricks:** translate guarded DuckDB expressions, time buckets and grouped statistics ([#797](https://github.com/sqlstack-io/sqlbabel/issues/797)) ([781becf](https://github.com/sqlstack-io/sqlbabel/commit/781becff6a41955ecd14d79bee596dabb4bb2936))
* **snowflake:** translate bounded spatial, sketch and numeric expressions ([#796](https://github.com/sqlstack-io/sqlbabel/issues/796)) ([c94fc1b](https://github.com/sqlstack-io/sqlbabel/commit/c94fc1bdc03c644bda9ce114741c4a29bd499991))

## [0.102.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.101.0...v0.102.0) (2026-12-17)


### Features

* **databricks:** translate more DuckDB expressions and reductions over inline rows ([#794](https://github.com/sqlstack-io/sqlbabel/issues/794)) ([7d6cc08](https://github.com/sqlstack-io/sqlbabel/commit/7d6cc08adc483e47a11cd3ba9a676fab22a517b8))


### Bug Fixes

* **snowflake:** preserve named offset clocks and date separator errors ([#793](https://github.com/sqlstack-io/sqlbabel/issues/793)) ([1cad69f](https://github.com/sqlstack-io/sqlbabel/commit/1cad69f95fc39b0ebdd71a2c81cb4ff28f7e2c7f))

## [0.101.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.100.0...v0.101.0) (2026-12-17)


### Features

* **databricks:** translate DuckDB repeated rows, ordered limits and text patterns ([#790](https://github.com/sqlstack-io/sqlbabel/issues/790)) ([3be7afb](https://github.com/sqlstack-io/sqlbabel/commit/3be7afb75b010291dc7aaa075403c690aff707c9))
* **snowflake:** preserve typed fields and exact numeric inputs ([#788](https://github.com/sqlstack-io/sqlbabel/issues/788)) ([9edbc41](https://github.com/sqlstack-io/sqlbabel/commit/9edbc4143d59707d433063c85caed52f8ce9217d))

## [0.100.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.99.0...v0.100.0) (2026-12-17)


### Features

* **databricks:** translate more DuckDB JSON, record, list and query forms ([#787](https://github.com/sqlstack-io/sqlbabel/issues/787)) ([9556669](https://github.com/sqlstack-io/sqlbabel/commit/9556669740f1c7bc79546416b65feac9f2bee223))
* **snowflake:** compare FLOAT arrays and objects before rendering DISTINCT results ([#781](https://github.com/sqlstack-io/sqlbabel/issues/781)) ([07f7d93](https://github.com/sqlstack-io/sqlbabel/commit/07f7d93513516839c18b1db28ec2cfa338f57501))


### Bug Fixes

* **evidence:** recognize declared Snowflake boolean and row-count compile failures ([#789](https://github.com/sqlstack-io/sqlbabel/issues/789)) ([4ffe335](https://github.com/sqlstack-io/sqlbabel/commit/4ffe335f16606b1f9d1f5d1e910a07a314752532))

## [0.99.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.98.0...v0.99.0) (2026-12-17)


### Features

* **databricks:** translate DuckDB scalars, reductions, lists and typed casts ([#783](https://github.com/sqlstack-io/sqlbabel/issues/783)) ([86c2dca](https://github.com/sqlstack-io/sqlbabel/commit/86c2dca7e1821ce430d311ab4865ebf8bdcee0a2))
* **snowflake:** preserve local clock fields, quoted formats and binary padding ([#779](https://github.com/sqlstack-io/sqlbabel/issues/779)) ([ef73c55](https://github.com/sqlstack-io/sqlbabel/commit/ef73c5549074018ed022744e489961baa99259e9))


### Bug Fixes

* **snowflake:** reject missing separators between planar coordinates ([#784](https://github.com/sqlstack-io/sqlbabel/issues/784)) ([3924979](https://github.com/sqlstack-io/sqlbabel/commit/3924979f87e7cb4c9a26ad78c1c436beeb75167b))

## [0.98.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.97.0...v0.98.0) (2026-12-17)


### Features

* **databricks:** translate typed DuckDB queries and compare their recorded results ([#771](https://github.com/sqlstack-io/sqlbabel/issues/771)) ([d4c08d3](https://github.com/sqlstack-io/sqlbabel/commit/d4c08d344ad1e180ab339b74fc4da29c3fd7a64e))


### Bug Fixes

* **snowflake:** refuse suffixes that overwrite formatted nanoseconds ([#777](https://github.com/sqlstack-io/sqlbabel/issues/777)) ([3e08de0](https://github.com/sqlstack-io/sqlbabel/commit/3e08de0051ed5dc14d8e925f42d13d5462ea02f3))

## [0.97.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.96.0...v0.97.0) (2026-12-16)


### Features

* **snowflake:** translate typed maps, variant values and planar geometry and verify table changes ([#775](https://github.com/sqlstack-io/sqlbabel/issues/775)) ([0288f36](https://github.com/sqlstack-io/sqlbabel/commit/0288f36f13cf704803a7d3dc23a99c150be8b008))

## [0.96.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.95.0...v0.96.0) (2026-12-16)


### Features

* **snowflake:** translate 55 aggregate metrics and 30 binary forms ([#773](https://github.com/sqlstack-io/sqlbabel/issues/773)) ([cb2f7a3](https://github.com/sqlstack-io/sqlbabel/commit/cb2f7a3f2e9df133d0cfb234621e2d221104b675))

## [0.95.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.94.0...v0.95.0) (2026-12-16)


### Features

* **snowflake:** translate outlier, probability and statistical data metrics ([#768](https://github.com/sqlstack-io/sqlbabel/issues/768)) ([9ddcc8a](https://github.com/sqlstack-io/sqlbabel/commit/9ddcc8a58f725f3e58290ebcb069ea5a157cb015))

## [0.94.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.93.0...v0.94.0) (2026-12-16)


### Features

* **databricks:** show view definitions and guard empty extended listings ([#764](https://github.com/sqlstack-io/sqlbabel/issues/764)) ([a7dbf37](https://github.com/sqlstack-io/sqlbabel/commit/a7dbf3782a9ac2a4b85e7e9ec25dc66771b5c315))
* **snowflake:** translate 27 data metrics over physical table projections ([#765](https://github.com/sqlstack-io/sqlbabel/issues/765)) ([1fee717](https://github.com/sqlstack-io/sqlbabel/commit/1fee717503139b146c5e6bdd6d6b9eab2a045149))


### Bug Fixes

* **snowflake:** refuse cube root rounding differences by default ([#763](https://github.com/sqlstack-io/sqlbabel/issues/763)) ([7dfa9bf](https://github.com/sqlstack-io/sqlbabel/commit/7dfa9bf8e7ba285eefcf25783c6d2599c5bab03a))

## [0.93.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.92.0...v0.93.0) (2026-12-16)


### Features

* **snowflake:** keep nested FLOAT values on the false branch of nullable IFF ([#761](https://github.com/sqlstack-io/sqlbabel/issues/761)) ([9dce2e1](https://github.com/sqlstack-io/sqlbabel/commit/9dce2e106d300de7ab39628a7a2257ff2ac4ebb1))
* **snowflake:** retain explicit offsets through CTE aliases and filters ([#760](https://github.com/sqlstack-io/sqlbabel/issues/760)) ([b772a30](https://github.com/sqlstack-io/sqlbabel/commit/b772a305c836a947b17d5b38cf3e79f54c66571a))

## [0.92.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.91.0...v0.92.0) (2026-12-16)


### Features

* **coverage:** classify BigQuery and DuckDB translation limits without changing scores ([#758](https://github.com/sqlstack-io/sqlbabel/issues/758)) ([2497712](https://github.com/sqlstack-io/sqlbabel/commit/24977125d429c0474f50108e039f25e9de25f987))
* **snowflake:** distinguish malformed JSON tokens from single-quoted text ([#757](https://github.com/sqlstack-io/sqlbabel/issues/757)) ([97725fc](https://github.com/sqlstack-io/sqlbabel/commit/97725fcdfd7df54e0a95d3d6090edf8fbec97e5d))
* **snowflake:** skip undefined array positions in isolated FLATTEN calls ([#755](https://github.com/sqlstack-io/sqlbabel/issues/755)) ([ced4dd2](https://github.com/sqlstack-io/sqlbabel/commit/ced4dd2ab0f051940e7269c74c18a907fe023474))

## [0.91.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.90.0...v0.91.0) (2026-12-16)


### Features

* **bigquery:** convert bounded window transforms and geography text, guard temporal bounds ([#751](https://github.com/sqlstack-io/sqlbabel/issues/751)) ([a6c7195](https://github.com/sqlstack-io/sqlbabel/commit/a6c7195268c54b88e4a3f5ba4a9aa4fd0c61165d))
* **snowflake:** format numeric overflow and preserve wide medians and timestamp results ([#752](https://github.com/sqlstack-io/sqlbabel/issues/752)) ([fbdfb3b](https://github.com/sqlstack-io/sqlbabel/commit/fbdfb3bd5c358ee9ddecb39320f5915bda14ee59))
* **snowflake:** preserve scalar types in structured JSON reads ([#754](https://github.com/sqlstack-io/sqlbabel/issues/754)) ([efd0c3e](https://github.com/sqlstack-io/sqlbabel/commit/efd0c3ece4d031f99ef34414e3ee9d9298ff4eb7))

## [0.90.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.89.0...v0.90.0) (2026-12-16)


### Features

* **bigquery:** convert categorical encoders, paired features and term counts ([#748](https://github.com/sqlstack-io/sqlbabel/issues/748)) ([107bb21](https://github.com/sqlstack-io/sqlbabel/commit/107bb21224f1d104a77a29db76a86edd04e7cb23))
* **snowflake:** keep explicit timestamp offsets through a simple CTE ([#746](https://github.com/sqlstack-io/sqlbabel/issues/746)) ([76dc92d](https://github.com/sqlstack-io/sqlbabel/commit/76dc92dc530fc675fc25d7710c09ad4b39fd567b))


### Bug Fixes

* explain nullable NOT IN refusals and check strict replay outcomes ([#749](https://github.com/sqlstack-io/sqlbabel/issues/749)) ([72d6bfa](https://github.com/sqlstack-io/sqlbabel/commit/72d6bfa8b6498388755bd46f3813028680cb6759))

## [0.89.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.88.0...v0.89.0) (2026-12-15)


### Features

* **bigquery:** convert conditional errors, text analysis and the UTC session variable ([#745](https://github.com/sqlstack-io/sqlbabel/issues/745)) ([008ac57](https://github.com/sqlstack-io/sqlbabel/commit/008ac5757b10c9a2b28262670161a25761a61c16))
* **duckdb:** preserve scalar boundaries and guard lossy BigQuery results ([#743](https://github.com/sqlstack-io/sqlbabel/issues/743)) ([1622b65](https://github.com/sqlstack-io/sqlbabel/commit/1622b65bcefd2e8d9f11233efa82571817fbc5d1))
* **snowflake:** preserve variant types through selection and aggregation ([#744](https://github.com/sqlstack-io/sqlbabel/issues/744)) ([c1bc8de](https://github.com/sqlstack-io/sqlbabel/commit/c1bc8dee1698da1f877e910d0f18b5ef2e462d77))

## [0.88.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.87.0...v0.88.0) (2026-12-15)


### Features

* configure known differences and guard Snowflake FLOAT averages ([#740](https://github.com/sqlstack-io/sqlbabel/issues/740)) ([ad12588](https://github.com/sqlstack-io/sqlbabel/commit/ad125889cbdbdca3caa935a12e931be07b40c652))
* guard aggregate ties and offer explicit rounding and ordering choices ([#739](https://github.com/sqlstack-io/sqlbabel/issues/739)) ([805ebf2](https://github.com/sqlstack-io/sqlbabel/commit/805ebf2885b49ce401908627c6551cb88408b085))
* **snowflake:** use checked non-null outputs for NOT IN subqueries ([#741](https://github.com/sqlstack-io/sqlbabel/issues/741)) ([c77735f](https://github.com/sqlstack-io/sqlbabel/commit/c77735f152c7fc76789b086e32d298beff596b01))

## [0.87.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.86.1...v0.87.0) (2026-12-15)


### Features

* convert arrays and ordered aggregates between BigQuery and DuckDB ([#734](https://github.com/sqlstack-io/sqlbabel/issues/734)) ([4937943](https://github.com/sqlstack-io/sqlbabel/commit/4937943dd220c799541e970fe49c6dc4c610a4c8))
* **duckdb:** preserve ordered JSON members and duplicate keys in BigQuery ([#738](https://github.com/sqlstack-io/sqlbabel/issues/738)) ([84b5fa7](https://github.com/sqlstack-io/sqlbabel/commit/84b5fa72a12a336a970071a242e0a41f23d0cb0e))
* **snowflake:** preserve local clocks, epoch precision and expression types ([#733](https://github.com/sqlstack-io/sqlbabel/issues/733)) ([55ee7b6](https://github.com/sqlstack-io/sqlbabel/commit/55ee7b6a9d127201327e0866adf18f28da03897d))
* **snowflake:** run partitioned Python table functions, read XML and bind decimal averages ([#736](https://github.com/sqlstack-io/sqlbabel/issues/736)) ([72ea52f](https://github.com/sqlstack-io/sqlbabel/commit/72ea52f38875f4564106fe0c9107581caeed68a7))


### Bug Fixes

* **snowflake:** refuse unsafe paired NOT IN subqueries ([#732](https://github.com/sqlstack-io/sqlbabel/issues/732)) ([2341f04](https://github.com/sqlstack-io/sqlbabel/commit/2341f04525bb1d879a3d5b7737dea1743c51141b))
* **snowflake:** return NULL for padded full ISO dates in TRY_TO_DATE ([#737](https://github.com/sqlstack-io/sqlbabel/issues/737)) ([a019e5c](https://github.com/sqlstack-io/sqlbabel/commit/a019e5ccb07d61dbd22b3d1a08dfcd12a46e8632))

## [0.86.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.86.0...v0.86.1) (2026-12-15)


### Bug Fixes

* **databricks:** preserve CHAR and VARCHAR widths in collated cast targets ([#730](https://github.com/sqlstack-io/sqlbabel/issues/730)) ([0bea1f5](https://github.com/sqlstack-io/sqlbabel/commit/0bea1f55f851f21d16a107a1b14b39f3597423f5))

## [0.86.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.85.0...v0.86.0) (2026-12-15)


### Features

* **bigquery:** convert numeric pictures and JSON object operations ([#728](https://github.com/sqlstack-io/sqlbabel/issues/728)) ([dbf7e41](https://github.com/sqlstack-io/sqlbabel/commit/dbf7e4106825df159f7a4db1bec3130c265f1849))

## [0.85.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.84.0...v0.85.0) (2026-12-15)


### Features

* **databricks:** preserve stable ARRAY_SORT comparator order for integers and strings ([#726](https://github.com/sqlstack-io/sqlbabel/issues/726)) ([cc48419](https://github.com/sqlstack-io/sqlbabel/commit/cc48419c6e3786503ed55f402f459de97404a61a))

## [0.84.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.83.0...v0.84.0) (2026-12-14)


### Features

* **snowflake:** convert regression pairs, window ranks and generator sequences ([#724](https://github.com/sqlstack-io/sqlbabel/issues/724)) ([c318685](https://github.com/sqlstack-io/sqlbabel/commit/c318685613c998a2b372dd6f24f50146f02c7d62))

## [0.83.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.82.0...v0.83.0) (2026-12-14)


### Features

* **snowflake:** convert calendar, period, spatial, vector and IP expressions ([#722](https://github.com/sqlstack-io/sqlbabel/issues/722)) ([fb46ddd](https://github.com/sqlstack-io/sqlbabel/commit/fb46ddd5e3d40f55da61c88572f596af3d4ee51c))

## [0.82.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.81.0...v0.82.0) (2026-12-14)


### Features

* **snowflake:** convert numeric, text and encoding functions with exact rounding ([#719](https://github.com/sqlstack-io/sqlbabel/issues/719)) ([a0f2b8b](https://github.com/sqlstack-io/sqlbabel/commit/a0f2b8bca73d5ef43446df19e44d701614feb9ae))


### Bug Fixes

* **snowflake:** preserve window key precision and nested FLOATs through IFF ([#721](https://github.com/sqlstack-io/sqlbabel/issues/721)) ([2f7bd2c](https://github.com/sqlstack-io/sqlbabel/commit/2f7bd2c25f714ac8859ceb2b8928f3fa1cb77e18))

## [0.81.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.80.0...v0.81.0) (2026-12-14)


### Features

* **snowflake:** preserve lateral input identity and convert array and variant operations ([#717](https://github.com/sqlstack-io/sqlbabel/issues/717)) ([8dfc03c](https://github.com/sqlstack-io/sqlbabel/commit/8dfc03ca79a250b770cdc5ad9b622c1b8256cfef))

## [0.80.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.79.0...v0.80.0) (2026-12-14)


### Features

* **bigquery:** convert named unions, pipe joins, ML transforms and array operations ([#711](https://github.com/sqlstack-io/sqlbabel/issues/711)) ([1a1d36d](https://github.com/sqlstack-io/sqlbabel/commit/1a1d36da53300caafd73709fcf51188d8a22015d))
* **databricks:** build initial AUTO CDC tables and preserve parser policies and nanosecond reads ([#713](https://github.com/sqlstack-io/sqlbabel/issues/713)) ([1c10543](https://github.com/sqlstack-io/sqlbabel/commit/1c1054344adf3a317f40481fba2a605dd868d7ba))
* **duckdb:** convert literal VALUES fixtures with column aliases to BigQuery ([#714](https://github.com/sqlstack-io/sqlbabel/issues/714)) ([8d2003c](https://github.com/sqlstack-io/sqlbabel/commit/8d2003c1d25f2f06b652db7e31664c7b53dd6076))


### Bug Fixes

* **databricks:** match Unicode session gaps and verify window rejections ([#710](https://github.com/sqlstack-io/sqlbabel/issues/710)) ([9d60f27](https://github.com/sqlstack-io/sqlbabel/commit/9d60f27dc7a90b9c5ce54dada2f60aab1f9df9fd))

## [0.79.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.78.0...v0.79.0) (2026-12-14)


### Features

* **bigquery:** convert clock calls, preserve SQL nulls and add DuckDB JavaScript helpers ([#707](https://github.com/sqlstack-io/sqlbabel/issues/707)) ([b26dc35](https://github.com/sqlstack-io/sqlbabel/commit/b26dc35de11eb58890f731cee7a6b528fbca151c))
* **databricks:** convert SESSION_WINDOW per row and as a GROUP BY key ([#708](https://github.com/sqlstack-io/sqlbabel/issues/708)) ([62eebef](https://github.com/sqlstack-io/sqlbabel/commit/62eebeff004009f3e7dffd9b80df4a59de1bbd68))

## [0.78.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.77.1...v0.78.0) (2026-12-13)


### Features

* **databricks:** convert partition, cache, repair and class-function statements as Databricks runs them ([#706](https://github.com/sqlstack-io/sqlbabel/issues/706)) ([96c7318](https://github.com/sqlstack-io/sqlbabel/commit/96c7318b45249377d6994df151956aaf7e8cb81e))
* **databricks:** convert VARIANT inputs, FROM_JSON modes, WINDOW, nested arrays and DATE_FORMAT pattern columns ([#703](https://github.com/sqlstack-io/sqlbabel/issues/703)) ([404e8db](https://github.com/sqlstack-io/sqlbabel/commit/404e8db4f0a80a2836e32be00d77791c62e478a8))
* **duckdb:** convert prepared INSERTs, ADD COLUMN defaults and regexp_split_to_table to BigQuery ([#705](https://github.com/sqlstack-io/sqlbabel/issues/705)) ([57ce473](https://github.com/sqlstack-io/sqlbabel/commit/57ce473c0be95f346f6bd68e318ec5838228b91c))
* **snowflake:** convert SYSDATE, windowed MEDIAN, HASH_AGG and ARRAY_AGG, tuple IN and TO_TIMESTAMP_LTZ ([#701](https://github.com/sqlstack-io/sqlbabel/issues/701)) ([86a4154](https://github.com/sqlstack-io/sqlbabel/commit/86a4154228641af467ca34c5b3f9cb0f7870a9de))

## [0.77.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.77.0...v0.77.1) (2026-12-13)


### Bug Fixes

* **duckdb:** keep TRY_CAST and try_strptime from raising where DuckDB returns NULL ([#700](https://github.com/sqlstack-io/sqlbabel/issues/700)) ([329f187](https://github.com/sqlstack-io/sqlbabel/commit/329f18760d988b2b66c37b628f6a702541a4f997))

## [0.77.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.76.0...v0.77.0) (2026-12-13)


### Features

* **duckdb:** convert transactions, variables, PIVOT, UNPIVOT and COLUMNS to BigQuery ([#698](https://github.com/sqlstack-io/sqlbabel/issues/698)) ([7180be9](https://github.com/sqlstack-io/sqlbabel/commit/7180be91eb2fb8ecb49a8ca2ae203c4eb2b52ab6))

## [0.76.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.75.1...v0.76.0) (2026-12-13)


### Features

* **databricks:** convert collection, map, VARIANT and clock forms ([#690](https://github.com/sqlstack-io/sqlbabel/issues/690)) ([08d1c23](https://github.com/sqlstack-io/sqlbabel/commit/08d1c23c6c812d741a94f0f36612c60f47e1e640))
* **databricks:** write geometry text as Databricks does and declare four loud divergences ([#694](https://github.com/sqlstack-io/sqlbabel/issues/694)) ([068dd73](https://github.com/sqlstack-io/sqlbabel/commit/068dd736663052dc6dd3ac73445d3bb5bf42ad21))
* **duckdb:** convert list builders, select-list unnest, DISTINCT ON and DOUBLE medians to BigQuery ([#695](https://github.com/sqlstack-io/sqlbabel/issues/695)) ([7b20260](https://github.com/sqlstack-io/sqlbabel/commit/7b202601165e593c1c170599f6cb8c60f721ca80))
* **postgres:** meet type obligations with rows cases on values PostgreSQL accepts ([#696](https://github.com/sqlstack-io/sqlbabel/issues/696)) ([c509a7b](https://github.com/sqlstack-io/sqlbabel/commit/c509a7b4338378f2c1eabe9a71f27db8ed9104c7))


### Bug Fixes

* **databricks:** stop refusing recorded geometry text and shapes, and fix the obligation stand-ins ([#697](https://github.com/sqlstack-io/sqlbabel/issues/697)) ([b0930c3](https://github.com/sqlstack-io/sqlbabel/commit/b0930c3644e3db3c34a78beee704f48889a26746))
* **duckdb:** refuse BigQuery CASE and IF branches that may merge 0.0 and -0.0 ([#692](https://github.com/sqlstack-io/sqlbabel/issues/692)) ([6500080](https://github.com/sqlstack-io/sqlbabel/commit/6500080ec622c0e4b545f1785c22f596747ed0e2))
* **duckdb:** write constant rows for BigQuery as UNNEST of STRUCTs, keeping each zero's sign ([#689](https://github.com/sqlstack-io/sqlbabel/issues/689)) ([5f0d9d4](https://github.com/sqlstack-io/sqlbabel/commit/5f0d9d476964548dcef583ed11273c2288a8a77e))

## [0.75.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.75.0...v0.75.1) (2026-12-13)


### Bug Fixes

* **duckdb:** refuse BigQuery set operations that may merge 0.0 and -0.0 ([#687](https://github.com/sqlstack-io/sqlbabel/issues/687)) ([328d4d3](https://github.com/sqlstack-io/sqlbabel/commit/328d4d305ef79316f36c667d678063f8b2393bc5))

## [0.75.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.74.0...v0.75.0) (2026-12-12)


### Features

* **check:** report unknown columns in closed scopes for PostgreSQL and SQLite ([#682](https://github.com/sqlstack-io/sqlbabel/issues/682)) ([4d4759f](https://github.com/sqlstack-io/sqlbabel/commit/4d4759f832660e0616bb9cbb1636b270b8784ad4))
* **databricks:** convert approximate aggregates within their documented bounds ([#688](https://github.com/sqlstack-io/sqlbabel/issues/688)) ([1b5bdb1](https://github.com/sqlstack-io/sqlbabel/commit/1b5bdb146a78eed2696a3dcbc8c5a77499cb06cc))
* **databricks:** convert TYPEOF of nested types, DECIMAL elements, UNIFORM and RESET of the time parser policy ([#684](https://github.com/sqlstack-io/sqlbabel/issues/684)) ([153508f](https://github.com/sqlstack-io/sqlbabel/commit/153508fcbc5843fd29d6262c3708d23f895d128c))
* **duckdb:** convert closing functions to BigQuery ([#681](https://github.com/sqlstack-io/sqlbabel/issues/681)) ([82d0861](https://github.com/sqlstack-io/sqlbabel/commit/82d08610dee7616b05b972ca9e4e9c6bcd3bd919))
* **evidence:** record each BigQuery result under its own job ID ([#686](https://github.com/sqlstack-io/sqlbabel/issues/686)) ([2edf79e](https://github.com/sqlstack-io/sqlbabel/commit/2edf79e0691429a333fe94494239763b00f2100e))


### Bug Fixes

* **databricks:** declare the session time zone for timestamps and their text ([#679](https://github.com/sqlstack-io/sqlbabel/issues/679)) ([d1e14d6](https://github.com/sqlstack-io/sqlbabel/commit/d1e14d631bcc70883ebb04fa2a457b9e2ff321ab))
* **databricks:** keep a cast's collation, converting UTF8_BINARY and refusing the rest ([#685](https://github.com/sqlstack-io/sqlbabel/issues/685)) ([bcd674c](https://github.com/sqlstack-io/sqlbabel/commit/bcd674c0c23577bdab784a2b026f0419429eadd3))

## [0.74.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.73.0...v0.74.0) (2026-12-12)


### Features

* **databricks:** code US-ASCII and UTF-16BE, and extract with column patterns Java and RE2 read alike ([#674](https://github.com/sqlstack-io/sqlbabel/issues/674)) ([aa29d82](https://github.com/sqlstack-io/sqlbabel/commit/aa29d828209061a87dacb7e45db11ee669b40f32))
* **databricks:** convert an INSERT of literals after SET ANSI_MODE = FALSE ([#665](https://github.com/sqlstack-io/sqlbabel/issues/665)) ([0b3aa74](https://github.com/sqlstack-io/sqlbabel/commit/0b3aa7423e297f4f41ae7192cb6e8ac540ff5229))
* **databricks:** convert GEOMETRY SRIDs and GEOGRAPHY results as Databricks writes them ([#668](https://github.com/sqlstack-io/sqlbabel/issues/668)) ([47b3cca](https://github.com/sqlstack-io/sqlbabel/commit/47b3cca3f33020b85e345cf187d437ab84c5479b))
* **databricks:** convert random draws, streaming tables, view column masks and arrays of structs ([#676](https://github.com/sqlstack-io/sqlbabel/issues/676)) ([ade2145](https://github.com/sqlstack-io/sqlbabel/commit/ade2145c35b7ed5bee51876c8803b34a79748bfa))


### Bug Fixes

* **bigquery:** spell out NULL order and fix percentile and JSON nulls ([#675](https://github.com/sqlstack-io/sqlbabel/issues/675)) ([16f0c7c](https://github.com/sqlstack-io/sqlbabel/commit/16f0c7c8e0e2fea12e12d40e70fb8c80cf56a39c))
* convert effect scripts and declare PostgreSQL's UTC sessions ([#678](https://github.com/sqlstack-io/sqlbabel/issues/678)) ([8a5b843](https://github.com/sqlstack-io/sqlbabel/commit/8a5b843e144314815d8f53758c6e32e22a9ae8cd))
* **databricks:** type a minus written on an integer literal as Spark's signed literal ([#666](https://github.com/sqlstack-io/sqlbabel/issues/666)) ([608a850](https://github.com/sqlstack-io/sqlbabel/commit/608a850bfcb8d750d61a419590c839385337b063))

## [0.73.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.72.0...v0.73.0) (2026-12-12)


### Features

* **bigquery:** convert JSON, STRUCT, RANGE, DDL, DML and transactions to DuckDB ([#669](https://github.com/sqlstack-io/sqlbabel/issues/669)) ([115a126](https://github.com/sqlstack-io/sqlbabel/commit/115a12676696d7c975cd9bbe1b46f0d89cce6c09))
* **bigquery:** rely on zone_rules where a statement reads a region's rules ([#660](https://github.com/sqlstack-io/sqlbabel/issues/660)) ([1802a37](https://github.com/sqlstack-io/sqlbabel/commit/1802a37c87c031a70622915a78076188e512c8bc))
* **bigquery:** translate queries, aggregates, windows and arrays to DuckDB ([#655](https://github.com/sqlstack-io/sqlbabel/issues/655)) ([e4c7562](https://github.com/sqlstack-io/sqlbabel/commit/e4c7562c4c21b463a362ec4ea745460d04b3a0a0))
* **bigquery:** translate the statistical aggregates with floats whose last digits may differ ([#659](https://github.com/sqlstack-io/sqlbabel/issues/659)) ([a084edd](https://github.com/sqlstack-io/sqlbabel/commit/a084edd66524726355b56b62d667c4a24ebc82cb))
* **clickhouse:** convert ClickHouse numbers, types, operators and conversions to DuckDB ([#646](https://github.com/sqlstack-io/sqlbabel/issues/646)) ([33e72da](https://github.com/sqlstack-io/sqlbabel/commit/33e72da45fb8dc80e85b7818a6bdb0bbd11e2ff4))
* **databricks:** convert statements after ANSI_MODE's start value, SET, SET -v and unsetting a query tag ([#653](https://github.com/sqlstack-io/sqlbabel/issues/653)) ([6981406](https://github.com/sqlstack-io/sqlbabel/commit/6981406c8bb2c39771d14c7971bb04646cddaf28))
* **databricks:** convert statements after SET PATH, and pass a SQL function a column of its parameter's type ([#664](https://github.com/sqlstack-io/sqlbabel/issues/664)) ([600c84a](https://github.com/sqlstack-io/sqlbabel/commit/600c84aa35ff2928af746588d56625cc3bf945f5))
* **databricks:** convert the clock functions and DATEPART ([4848d49](https://github.com/sqlstack-io/sqlbabel/commit/4848d491445f3baf51fc38c34ff06f4a924f6983))
* **databricks:** convert the floating-point functions within 16 units in the last place ([#662](https://github.com/sqlstack-io/sqlbabel/issues/662)) ([ea76b78](https://github.com/sqlstack-io/sqlbabel/commit/ea76b786e4769dcc4568dd389798e94415f297a3))
* **databricks:** convert the zone functions for region names and read timestamp text with a T ([#656](https://github.com/sqlstack-io/sqlbabel/issues/656)) ([d1b3aac](https://github.com/sqlstack-io/sqlbabel/commit/d1b3aace74d5874d43002bad7393d07dbfbb2104))
* **databricks:** infer BOOLEAN, DATE, TIMESTAMP, DECIMAL and more CSV field types in SCHEMA_OF_CSV ([#641](https://github.com/sqlstack-io/sqlbabel/issues/641)) ([a683c1a](https://github.com/sqlstack-io/sqlbabel/commit/a683c1acb1fa34bdd593ec0b07c93ed73b2715a1))
* **databricks:** keep a case's volumes in the effect catalog ([#673](https://github.com/sqlstack-io/sqlbabel/issues/673)) ([ea98e24](https://github.com/sqlstack-io/sqlbabel/commit/ea98e24f517af3e1e7e9b88d3001730f6550adc9))
* **databricks:** read a masked column through its mask function ([#672](https://github.com/sqlstack-io/sqlbabel/issues/672)) ([2a1c78c](https://github.com/sqlstack-io/sqlbabel/commit/2a1c78c0ec5435b33b35fe6f609987e2db427748))
* **databricks:** read a VARIANT as DECIMAL in VARIANT_GET and TRY_VARIANT_GET ([#642](https://github.com/sqlstack-io/sqlbabel/issues/642)) ([7524a3a](https://github.com/sqlstack-io/sqlbabel/commit/7524a3ae89b58d114b9718b9861f9199544c9d96))
* **databricks:** read DOUBLE, BOOLEAN, DATE and TIMESTAMP fields in FROM_JSON ([#639](https://github.com/sqlstack-io/sqlbabel/issues/639)) ([0108304](https://github.com/sqlstack-io/sqlbabel/commit/0108304980a15ed473f71a22256d074066ab3428))
* **databricks:** read FROM_CSV with a sep option and BOOLEAN, DATE and TIMESTAMP fields ([#645](https://github.com/sqlstack-io/sqlbabel/issues/645)) ([da7ebe3](https://github.com/sqlstack-io/sqlbabel/commit/da7ebe39cf047caf47bbf7e34bcfc8041024227f))
* **databricks:** read FROM_JSON into a top-level ARRAY or MAP from STRING ([#648](https://github.com/sqlstack-io/sqlbabel/issues/648)) ([8d49c34](https://github.com/sqlstack-io/sqlbabel/commit/8d49c3427f9839788c357cc59e3c071c4c142969))
* **databricks:** read IP blocks written as bytes ([#651](https://github.com/sqlstack-io/sqlbabel/issues/651)) ([b3ab888](https://github.com/sqlstack-io/sqlbabel/commit/b3ab88860f3d5a8bbb57f9b517a6d36337d58364))
* **databricks:** read VARIANT_GET into ARRAY ([#652](https://github.com/sqlstack-io/sqlbabel/issues/652)) ([01dbd35](https://github.com/sqlstack-io/sqlbabel/commit/01dbd35d7aa66a9133303045932691316f0b2605))
* **databricks:** read VARIANT_GET into DOUBLE and BOOLEAN ([#649](https://github.com/sqlstack-io/sqlbabel/issues/649)) ([9f72e56](https://github.com/sqlstack-io/sqlbabel/commit/9f72e56df8b063069e4f7e092eafb6b806f3cb29))
* **databricks:** write nested structs, arrays, attributes and a rowTag in TO_XML ([#647](https://github.com/sqlstack-io/sqlbabel/issues/647)) ([677cdff](https://github.com/sqlstack-io/sqlbabel/commit/677cdffe8a137071da9218603c15b873c2dd6dcc))
* **duckdb:** convert DDL and DML to BigQuery ([#640](https://github.com/sqlstack-io/sqlbabel/issues/640)) ([2a15943](https://github.com/sqlstack-io/sqlbabel/commit/2a1594317e110a64ae420842dbad5b96ab2edf2f))


### Bug Fixes

* **bigquery:** look 24 hours back for the earlier reading of a repeated wall time ([#657](https://github.com/sqlstack-io/sqlbabel/issues/657)) ([31973d5](https://github.com/sqlstack-io/sqlbabel/commit/31973d52861b1c9f696f1a9466ce36b62437f6fd))
* **coverage:** key the OBJECT type a Databricks function's constant type string names ([#650](https://github.com/sqlstack-io/sqlbabel/issues/650)) ([56a69fd](https://github.com/sqlstack-io/sqlbabel/commit/56a69fd2e919f5d0b950db17ca98a544b2e0ab56))
* **databricks:** raise for DATE and TIMESTAMP text outside years 1 to 9999 in TO_JSON and TO_CSV ([#644](https://github.com/sqlstack-io/sqlbabel/issues/644)) ([646cd3d](https://github.com/sqlstack-io/sqlbabel/commit/646cd3db60df51393a603d133f9c28ea7fcd22bf))
* **databricks:** record a guard's divergence only where a rule writes the guard ([#667](https://github.com/sqlstack-io/sqlbabel/issues/667)) ([d2085b9](https://github.com/sqlstack-io/sqlbabel/commit/d2085b9b30cb24d2fcead0191f0028b34731b046))
* **databricks:** record zone_rules at the zone function, not wherever the SQL holds its lookup ([#663](https://github.com/sqlstack-io/sqlbabel/issues/663)) ([5de1db7](https://github.com/sqlstack-io/sqlbabel/commit/5de1db741077f16b0945802dcd9bb4588abaedba))
* **snowflake:** rely on zone_rules for CONVERT_TIMEZONE of a region name ([#661](https://github.com/sqlstack-io/sqlbabel/issues/661)) ([799589a](https://github.com/sqlstack-io/sqlbabel/commit/799589afc7796782c64d7b6bbeb60c7989fbbcf4))
* **verify:** name the case's own recorded engine when DuckDB fails or matches ([#671](https://github.com/sqlstack-io/sqlbabel/issues/671)) ([129120d](https://github.com/sqlstack-io/sqlbabel/commit/129120d0ad2572a6649696d9b3ec2bc9c397c283))

## [0.72.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.71.0...v0.72.0) (2026-12-10)


### Features

* **databricks:** write quoted strings and DOUBLE, DECIMAL, DATE and TIMESTAMP fields in TO_CSV and TO_JSON ([#637](https://github.com/sqlstack-io/sqlbabel/issues/637)) ([af3ba7b](https://github.com/sqlstack-io/sqlbabel/commit/af3ba7bda5edb3467d884d11a965655288f509e7))
* **duckdb:** convert joins, CTEs, subqueries and table functions to BigQuery ([#636](https://github.com/sqlstack-io/sqlbabel/issues/636)) ([c6d5243](https://github.com/sqlstack-io/sqlbabel/commit/c6d5243cbaa947a7f9bfa820b62ad3a020ff7423))

## [0.71.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.70.0...v0.71.0) (2026-12-10)


### Features

* **coverage:** link function names by column type through [[within]] ([#621](https://github.com/sqlstack-io/sqlbabel/issues/621)) ([40e9996](https://github.com/sqlstack-io/sqlbabel/commit/40e9996595ffdef3aac82b888b4df43683c7d327))
* **databricks:** adopt the Databricks SQL 2026.48 receipts for materialized views and streaming tables ([#635](https://github.com/sqlstack-io/sqlbabel/issues/635)) ([548d174](https://github.com/sqlstack-io/sqlbabel/commit/548d174f99ca0760bfec9114064d826041b0d5d9))
* **databricks:** convert JSON, CSV, XML and VARIANT functions from the recorded receipts ([#631](https://github.com/sqlstack-io/sqlbabel/issues/631)) ([378243b](https://github.com/sqlstack-io/sqlbabel/commit/378243b183a1ed92c02d70a5faf1aaba607d344b))
* **databricks:** read FROM_CSV's quoted and DOUBLE fields, and write DOUBLE struct fields ([#634](https://github.com/sqlstack-io/sqlbabel/issues/634)) ([1e1c728](https://github.com/sqlstack-io/sqlbabel/commit/1e1c728a7dcdeb139966da60bed03559ad88406b))
* **duckdb:** convert aggregates, windows and grouping to BigQuery ([#633](https://github.com/sqlstack-io/sqlbabel/issues/633)) ([2dd776c](https://github.com/sqlstack-io/sqlbabel/commit/2dd776c709e721d430d5a11c437b47b10aa01baa))
* **duckdb:** convert lists to BigQuery arrays ([#626](https://github.com/sqlstack-io/sqlbabel/issues/626)) ([0a7a337](https://github.com/sqlstack-io/sqlbabel/commit/0a7a3377eda84e91812c9fbbb89383eed05e23da))
* **duckdb:** convert structs, arrays and vectors to BigQuery ([#630](https://github.com/sqlstack-io/sqlbabel/issues/630)) ([6dbbe14](https://github.com/sqlstack-io/sqlbabel/commit/6dbbe148f132a941d27a628114f7dbc5b9d88f71))
* **evidence:** audit every dialect's repeats in CI ([#627](https://github.com/sqlstack-io/sqlbabel/issues/627)) ([37e54bf](https://github.com/sqlstack-io/sqlbabel/commit/37e54bf9cbb7f8e81c11ce7a640b88bc89ed3906))


### Bug Fixes

* **coverage:** charge a refusal to the statement it stopped at ([#625](https://github.com/sqlstack-io/sqlbabel/issues/625)) ([7ffe5f5](https://github.com/sqlstack-io/sqlbabel/commit/7ffe5f5800614ff77e15369ee0019ebe240970b1))
* **coverage:** fail closed on typed within links that the call's arguments don't support ([#624](https://github.com/sqlstack-io/sqlbabel/issues/624)) ([3e92d15](https://github.com/sqlstack-io/sqlbabel/commit/3e92d150d6a05377a293f11693a1a8d78c599b28))
* **databricks:** re-tag on evidence 877ba329 and cite the rows cases ([#628](https://github.com/sqlstack-io/sqlbabel/issues/628)) ([6a18f24](https://github.com/sqlstack-io/sqlbabel/commit/6a18f2456e92c49d22d55fe6a779d48a8172a0d6))
* **databricks:** read an expectation written after a pipeline column ([#632](https://github.com/sqlstack-io/sqlbabel/issues/632)) ([b9e9ef6](https://github.com/sqlstack-io/sqlbabel/commit/b9e9ef6e95a130c5977b8a8e8be900608236b716))
* **databricks:** read ST_SRID of TO_GEOMETRY and TRY_TO_GEOMETRY ([#629](https://github.com/sqlstack-io/sqlbabel/issues/629)) ([207e851](https://github.com/sqlstack-io/sqlbabel/commit/207e8513aac25a61be25f3233f82d712708d9904))

## [0.70.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.69.0...v0.70.0) (2026-12-09)


### Features

* **duckdb:** translate date functions and time zones to BigQuery ([#619](https://github.com/sqlstack-io/sqlbabel/issues/619)) ([23f039d](https://github.com/sqlstack-io/sqlbabel/commit/23f039de4b43c770690dd8c91481b58438253e8d))

## [0.69.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.68.0...v0.69.0) (2026-12-09)


### Features

* **databricks:** record effect cases on scratch volumes, files, streaming tables and masks ([#616](https://github.com/sqlstack-io/sqlbabel/issues/616)) ([a09d51d](https://github.com/sqlstack-io/sqlbabel/commit/a09d51dd4208be631460c01c04e16fc6256fa22b))
* **duckdb:** translate dates, times, timestamps and intervals to BigQuery ([#613](https://github.com/sqlstack-io/sqlbabel/issues/613)) ([544a748](https://github.com/sqlstack-io/sqlbabel/commit/544a7489490c87f6b1965d9a9439fd793a3b1713))


### Bug Fixes

* **evidence:** count a hand-written sibling's cases toward a case file's required inputs ([#614](https://github.com/sqlstack-io/sqlbabel/issues/614)) ([97c74e0](https://github.com/sqlstack-io/sqlbabel/commit/97c74e0edee4cd1650fe805e1897c49d9948a2b9))

## [0.68.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.67.0...v0.68.0) (2026-12-09)


### Features

* **databricks:** read and write GEOMETRY and GEOGRAPHY as WKT, WKB and GeoJSON ([#610](https://github.com/sqlstack-io/sqlbabel/issues/610)) ([ea466cd](https://github.com/sqlstack-io/sqlbabel/commit/ea466cd7c09f53ff9515c571b5e23214e4969b90))
* **duckdb:** convert JSON reads to BigQuery with DuckDB's number printing ([#609](https://github.com/sqlstack-io/sqlbabel/issues/609)) ([68b0658](https://github.com/sqlstack-io/sqlbabel/commit/68b065831440bb2edcc6f98a40b26bdb5db39c9e))

## [0.67.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.66.0...v0.67.0) (2026-12-09)


### Features

* **cli:** read sqlbabel.toml and one shared [allow] for every source dialect ([#604](https://github.com/sqlstack-io/sqlbabel/issues/604)) ([a6f6eb0](https://github.com/sqlstack-io/sqlbabel/commit/a6f6eb05d9eeac93dd7b9b35f1c4183594f753f0))
* **databricks:** convert scalar residue forms and FLOAT array results ([#608](https://github.com/sqlstack-io/sqlbabel/issues/608)) ([bb4520a](https://github.com/sqlstack-io/sqlbabel/commit/bb4520a928942aea898595a6eef1f89430bcb975))
* **duckdb:** translate printf, format, base conversions and byte sizes to BigQuery ([#607](https://github.com/sqlstack-io/sqlbabel/issues/607)) ([c8f8915](https://github.com/sqlstack-io/sqlbabel/commit/c8f8915017dd1e1e8610ccfe5da6070f5fa25387))
* **duckdb:** translate text, patterns and JSON to BigQuery ([#602](https://github.com/sqlstack-io/sqlbabel/issues/602)) ([02f0cef](https://github.com/sqlstack-io/sqlbabel/commit/02f0cefd5eb152bda1bda1e9a25446ec14ca85de))


### Bug Fixes

* **semantics:** read DuckDB alias struct fields and catalog-qualified names as DuckDB binds them ([#603](https://github.com/sqlstack-io/sqlbabel/issues/603)) ([4215312](https://github.com/sqlstack-io/sqlbabel/commit/421531244877494a12a569f7feab85d10baa6fda))

## [0.66.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.65.1...v0.66.0) (2026-12-09)


### Features

* **duckdb:** bind three-part names by their longest relation prefix ([#598](https://github.com/sqlstack-io/sqlbabel/issues/598)) ([511cb04](https://github.com/sqlstack-io/sqlbabel/commit/511cb0447ad0c6db48a5623623d2ee44591e79a4))
* **duckdb:** translate numbers, operators, casts and literals to BigQuery ([#599](https://github.com/sqlstack-io/sqlbabel/issues/599)) ([7a45b40](https://github.com/sqlstack-io/sqlbabel/commit/7a45b4024ebf7ed19f641d65102d1a40e9fd305b))
* **recorder:** run a case's setup statements before its query ([#597](https://github.com/sqlstack-io/sqlbabel/issues/597)) ([b157d1e](https://github.com/sqlstack-io/sqlbabel/commit/b157d1e374bb7c262299fd4da1d0a89a4c0ed099))


### Bug Fixes

* **semantics:** read a Snowflake three-part name as schema.table.column ([#601](https://github.com/sqlstack-io/sqlbabel/issues/601)) ([46c60ba](https://github.com/sqlstack-io/sqlbabel/commit/46c60bafea9376598cc95001397dbe4cf657107e))

## [0.65.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.65.0...v0.65.1) (2026-12-08)


### Bug Fixes

* **duckdb:** keep what each documented form wrote in the parser's tree ([#595](https://github.com/sqlstack-io/sqlbabel/issues/595)) ([ada1f26](https://github.com/sqlstack-io/sqlbabel/commit/ada1f2681f14891b70550594ef5fa5bb646c1c28))

## [0.65.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.64.1...v0.65.0) (2026-12-08)


### Features

* **convert:** translate BigQuery dates, times, intervals, formats and NET to DuckDB ([#586](https://github.com/sqlstack-io/sqlbabel/issues/586)) ([d1570e7](https://github.com/sqlstack-io/sqlbabel/commit/d1570e726d5b993bb81fce2ed7f57ab0a83eb2b0))
* **coverage:** mark what each obligation expects, and relabel error parity the source accepted ([#593](https://github.com/sqlstack-io/sqlbabel/issues/593)) ([0d85679](https://github.com/sqlstack-io/sqlbabel/commit/0d856793207e80623dfa5bde7ac90b9aa34272d2))
* **databricks:** convert the query shell, coarse TIME casts, collations and NULL operands ([59824ca](https://github.com/sqlstack-io/sqlbabel/commit/59824ca1e2283ab53964bd7ae4e32d7719a4776e))
* **syntax:** add DuckDB fields, variants and statements to the shared tree ([#591](https://github.com/sqlstack-io/sqlbabel/issues/591)) ([f5c3e86](https://github.com/sqlstack-io/sqlbabel/commit/f5c3e86cc34e9242d922b834f5cfba5eccce72ed))
* **syntax:** record the alias written for DuckDB's 128-bit and unsigned integer types ([#592](https://github.com/sqlstack-io/sqlbabel/issues/592)) ([67ca7a0](https://github.com/sqlstack-io/sqlbabel/commit/67ca7a0a1d59e7fb33275bc09f29e62646998fe9))


### Bug Fixes

* **duckdb:** write the syntax obligations as the DuckDB pages use each form ([#589](https://github.com/sqlstack-io/sqlbabel/issues/589)) ([bb2a505](https://github.com/sqlstack-io/sqlbabel/commit/bb2a5054fb4f09b06f40b98142220c68088cde92))
* **snowflake-syntax:** answer the parser review notes on types, procedure arguments and MERGE lists ([#587](https://github.com/sqlstack-io/sqlbabel/issues/587)) ([519cf27](https://github.com/sqlstack-io/sqlbabel/commit/519cf2765c13f0708ace3691300bda04d8bbc3e0))
* **snowflake-syntax:** refresh the CREATE OR ALTER and ALTER SECRET pins ([#582](https://github.com/sqlstack-io/sqlbabel/issues/582)) ([7e7b712](https://github.com/sqlstack-io/sqlbabel/commit/7e7b71291f325d1012f8b315c657a8e8e88ad646))

## [0.64.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.64.0...v0.64.1) (2026-12-08)


### Bug Fixes

* **snowflake-syntax:** keep a property list's written comma as a flag on its pair ([#583](https://github.com/sqlstack-io/sqlbabel/issues/583)) ([b36b6aa](https://github.com/sqlstack-io/sqlbabel/commit/b36b6aa29a8d4b3f9333ef4095c9c5f9cc0db758))

## [0.64.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.63.0...v0.64.0) (2026-12-08)


### Features

* **compare:** compare intervals by months, days and microseconds ([#578](https://github.com/sqlstack-io/sqlbabel/issues/578)) ([6b9920f](https://github.com/sqlstack-io/sqlbabel/commit/6b9920f29a4eaa7b8b252767005998fe040f3eb0))
* **convert:** translate BigQuery strings and BYTES to DuckDB ([#574](https://github.com/sqlstack-io/sqlbabel/issues/574)) ([32cee46](https://github.com/sqlstack-io/sqlbabel/commit/32cee46374e40383f043a7c5235014e4812111a9))
* **coverage:** require translation cases that pass distinct arguments ([#577](https://github.com/sqlstack-io/sqlbabel/issues/577)) ([668bf65](https://github.com/sqlstack-io/sqlbabel/commit/668bf6501171a36e5bff1da55214858666a4bd65))


### Bug Fixes

* **snowflake-syntax:** answer the Snowflake form reviews that need no new recording ([#576](https://github.com/sqlstack-io/sqlbabel/issues/576)) ([96b6886](https://github.com/sqlstack-io/sqlbabel/commit/96b688680800ac431d7fb512210ca2e69a5f85f3))

## [0.63.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.62.0...v0.63.0) (2026-12-08)


### Features

* **convert:** translate BigQuery numbers, operators and casts to DuckDB ([#572](https://github.com/sqlstack-io/sqlbabel/issues/572)) ([5eca16b](https://github.com/sqlstack-io/sqlbabel/commit/5eca16b9d33adc605ad97c4666fd8e15e5cdfa72))


### Bug Fixes

* **coverage:** number repeated list items in the Snowflake syntax cases ([#573](https://github.com/sqlstack-io/sqlbabel/issues/573)) ([a858bec](https://github.com/sqlstack-io/sqlbabel/commit/a858bec40e1d7d5b3c8f4f5d5114c273cc98bf4f))

## [0.62.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.61.0...v0.62.0) (2026-12-07)


### Features

* **bigquery:** verify the last graph, property graph, LOAD DATA and AI function forms ([#570](https://github.com/sqlstack-io/sqlbabel/issues/570)) ([cbe6e7d](https://github.com/sqlstack-io/sqlbabel/commit/cbe6e7d95aba6c82a452241e50a7ed6f88fe732f))


### Bug Fixes

* **coverage:** count PostgreSQL error-only cases as error parity ([#571](https://github.com/sqlstack-io/sqlbabel/issues/571)) ([737cb06](https://github.com/sqlstack-io/sqlbabel/commit/737cb06a8a1840377b2efa39f8856764baeab994))
* **coverage:** meet a type obligation only when a cited case returns rows ([#564](https://github.com/sqlstack-io/sqlbabel/issues/564)) ([ffdde83](https://github.com/sqlstack-io/sqlbabel/commit/ffdde83116392bb20be9177d1541ca55975f36c3))
* **databricks:** key FROM pipelines and cite the bracket sign subscripts ([#560](https://github.com/sqlstack-io/sqlbabel/issues/560)) ([de5d796](https://github.com/sqlstack-io/sqlbabel/commit/de5d79668d4572bd1e880845b3384b39ad3fb654))
* **website:** keep a week of deploys' hashed assets so cached pages load ([#569](https://github.com/sqlstack-io/sqlbabel/issues/569)) ([0336784](https://github.com/sqlstack-io/sqlbabel/commit/03367844e89bfe4d42e720a232c65f5335276b8f))

## [0.61.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.60.0...v0.61.0) (2026-12-07)


### Features

* **coverage:** let a signed retired statement leave the results baseline ([#562](https://github.com/sqlstack-io/sqlbabel/issues/562)) ([1ccb726](https://github.com/sqlstack-io/sqlbabel/commit/1ccb726fcc08d299082f4c5300bd63fc62ef5213))


### Bug Fixes

* **clickhouse:** parse quantified comparisons, typed parameters and four misread pages ([#561](https://github.com/sqlstack-io/sqlbabel/issues/561)) ([59afee4](https://github.com/sqlstack-io/sqlbabel/commit/59afee4235dc1ba3e4cd3e1fa12773d81299f772))
* **semantics:** check the column a field access reads ([#563](https://github.com/sqlstack-io/sqlbabel/issues/563)) ([494154d](https://github.com/sqlstack-io/sqlbabel/commit/494154dd905b6236f8cb4ad697da2b67c56ac644))

## [0.60.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.59.0...v0.60.0) (2026-12-07)


### Features

* **bigquery:** parse graph queries, patterns and graph functions ([#556](https://github.com/sqlstack-io/sqlbabel/issues/556)) ([ccdf040](https://github.com/sqlstack-io/sqlbabel/commit/ccdf040e3feb836e16dd35df1bdffb7c7adaec94))


### Bug Fixes

* **databricks:** reach the forms whose cited hand cases left them unmet ([#554](https://github.com/sqlstack-io/sqlbabel/issues/554)) ([deaeb07](https://github.com/sqlstack-io/sqlbabel/commit/deaeb071c23a97eaed9bd208592685d9a36a228e))

## [0.59.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.58.0...v0.59.0) (2026-12-07)


### Features

* **bigquery:** parse pipe syntax, privacy clauses and AI, ML and ObjectRef functions ([#551](https://github.com/sqlstack-io/sqlbabel/issues/551)) ([28d8083](https://github.com/sqlstack-io/sqlbabel/commit/28d8083dff1a6528e0614c2662da4e7dbdddfb64))

## [0.58.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.57.0...v0.58.0) (2026-12-07)


### Features

* **bigquery:** parse scripting, session, export and load statements ([#546](https://github.com/sqlstack-io/sqlbabel/issues/546)) ([fc808ad](https://github.com/sqlstack-io/sqlbabel/commit/fc808ad9d94290295123fac21fc84ccc5380e464))


### Bug Fixes

* **ci:** hold releasable pull requests queued ahead of the release pull request ([#549](https://github.com/sqlstack-io/sqlbabel/issues/549)) ([ebf8724](https://github.com/sqlstack-io/sqlbabel/commit/ebf8724309653aa46b1eb428ef1cb3ffea9984f5))
* **coverage:** keep a parenthesised list after a comma or parenthesis a position group ([#545](https://github.com/sqlstack-io/sqlbabel/issues/545)) ([b9cd762](https://github.com/sqlstack-io/sqlbabel/commit/b9cd7628adc00aaeba9e8cd14fb45e8c8e41c7c0))
* **semantics:** check a BigQuery range's element type as a cast target ([#547](https://github.com/sqlstack-io/sqlbabel/issues/547)) ([c352a44](https://github.com/sqlstack-io/sqlbabel/commit/c352a4431d515dee33f4e11b8369def19d6d9b68))
* **snowflake:** aggregate FLOATs made VARIANTs into an object that keeps them ([#548](https://github.com/sqlstack-io/sqlbabel/issues/548)) ([8615427](https://github.com/sqlstack-io/sqlbabel/commit/861542760b01a247f413063f30bfebc0f6467497))

## [0.57.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.56.0...v0.57.0) (2026-12-07)


### Features

* **bigquery:** fill system procedure arguments with the types their page declares ([#537](https://github.com/sqlstack-io/sqlbabel/issues/537)) ([8596751](https://github.com/sqlstack-io/sqlbabel/commit/8596751d0cacedeec6ba71d3b0b069b67a471315))
* **coverage:** key the types a Databricks MAP or STRUCT cast target holds ([#538](https://github.com/sqlstack-io/sqlbabel/issues/538)) ([52ab164](https://github.com/sqlstack-io/sqlbabel/commit/52ab164b76c5a67713d06f4497a8bea24fc99e68))


### Bug Fixes

* **coverage:** fail a baseline re-recorded below the target branch's ([#536](https://github.com/sqlstack-io/sqlbabel/issues/536)) ([8875be6](https://github.com/sqlstack-io/sqlbabel/commit/8875be6cea53a76337bd8579d022aeb5b40dc195))
* **coverage:** give later list items distinct values and keep form-id keys to their own forms ([#539](https://github.com/sqlstack-io/sqlbabel/issues/539)) ([3cedd2b](https://github.com/sqlstack-io/sqlbabel/commit/3cedd2b1528671a7fcb31cddaddb0d62363fdf73))
* **databricks:** key a dot on a MAP as the map dot, not the struct dot ([#544](https://github.com/sqlstack-io/sqlbabel/issues/544)) ([6aaf81b](https://github.com/sqlstack-io/sqlbabel/commit/6aaf81b5d1806a6b3fb06c5de355169b14b19272))
* **postgres:** name a copied column in the legacy COPY form's FORCE NOT NULL list ([#535](https://github.com/sqlstack-io/sqlbabel/issues/535)) ([32590c5](https://github.com/sqlstack-io/sqlbabel/commit/32590c5176b34d854ee0406367a9fff38d42bbbf))
* **snowflake:** compare a TIMESTAMP_NTZ with a sentinel beyond DuckDB's nanosecond range ([#543](https://github.com/sqlstack-io/sqlbabel/issues/543)) ([bfd6fd2](https://github.com/sqlstack-io/sqlbabel/commit/bfd6fd26ce790e73f6033b1209e4753085aa6581))

## [0.56.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.55.0...v0.56.0) (2026-12-06)


### Features

* **bigquery:** re-pin the reference pages and parse CALL statements ([#531](https://github.com/sqlstack-io/sqlbabel/issues/531)) ([3b74999](https://github.com/sqlstack-io/sqlbabel/commit/3b749997b9a995878db7348d591a18ab988d622b))


### Bug Fixes

* **postgres:** give each repeated list item a distinct name and refuse an accept case that repeats one ([#530](https://github.com/sqlstack-io/sqlbabel/issues/530)) ([686a9f7](https://github.com/sqlstack-io/sqlbabel/commit/686a9f77ff82feb10e4ca91abae560fc6376a9e0))

## [0.55.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.54.0...v0.55.0) (2026-12-06)


### Features

* **bigquery:** read and fill the remaining BigQuery ML and AI forms as their pages document them ([#521](https://github.com/sqlstack-io/sqlbabel/issues/521)) ([9dadd17](https://github.com/sqlstack-io/sqlbabel/commit/9dadd17d556973d9f8c66dfb187ea5439da80bbc))
* **bigquery:** read BigQuery ML, AI, search and object forms on trained models and fixtures ([#519](https://github.com/sqlstack-io/sqlbabel/issues/519)) ([0ca7fb8](https://github.com/sqlstack-io/sqlbabel/commit/0ca7fb84cf07568f32afdbf7b2e65f9c5f4b1ed5))
* **bigquery:** verify BigQuery's aggregate, sketch, window and MATCH_RECOGNIZE forms ([#505](https://github.com/sqlstack-io/sqlbabel/issues/505)) ([16ce979](https://github.com/sqlstack-io/sqlbabel/commit/16ce979bae14495a94e657f29d27ffd607b4d642))
* **coverage:** key Snowflake casts by the numeric and text type name they write ([#510](https://github.com/sqlstack-io/sqlbabel/issues/510)) ([131819f](https://github.com/sqlstack-io/sqlbabel/commit/131819f87e988e415200f65c9f14a852a600703f))
* **coverage:** key SQLite's aggregate, argument and join keyword forms ([#507](https://github.com/sqlstack-io/sqlbabel/issues/507)) ([e06aa4b](https://github.com/sqlstack-io/sqlbabel/commit/e06aa4b1bd9066851a0d0188c0d004183f1d27a8))
* **coverage:** key the Databricks spellings that share a node ([#498](https://github.com/sqlstack-io/sqlbabel/issues/498)) ([d5eaa40](https://github.com/sqlstack-io/sqlbabel/commit/d5eaa40638c81c54d73a15c6e46a2a82f867d839))
* **databricks:** convert the correlation, covariance, moment and regression aggregates ([#520](https://github.com/sqlstack-io/sqlbabel/issues/520)) ([a08c860](https://github.com/sqlstack-io/sqlbabel/commit/a08c8607fc5ab6bd14862968c382a6157fbec2c0))
* **databricks:** key the forms only their own hand cases show ([#494](https://github.com/sqlstack-io/sqlbabel/issues/494)) ([2a36e84](https://github.com/sqlstack-io/sqlbabel/commit/2a36e847fdce2b1f7137468c96d8b290766e4acd))


### Bug Fixes

* **bigquery:** check that the committed obligations and pinned cases are what the build writes ([#511](https://github.com/sqlstack-io/sqlbabel/issues/511)) ([e14bc59](https://github.com/sqlstack-io/sqlbabel/commit/e14bc5922ba687e1997d0cab6e60850cbdc7f02a))
* **bigquery:** fill function operands with the types their signatures accept ([#501](https://github.com/sqlstack-io/sqlbabel/issues/501)) ([8743600](https://github.com/sqlstack-io/sqlbabel/commit/874360027ce018dab0390a3301f343fdcd483876))
* **bigquery:** fill string, date, range and encryption operands with the types their signatures accept ([#508](https://github.com/sqlstack-io/sqlbabel/issues/508)) ([68dd38a](https://github.com/sqlstack-io/sqlbabel/commit/68dd38a3add97835015cf942159e27c7413076f5))
* **bigquery:** parse EXTRACT into the shared Extract node, keeping its AT TIME ZONE ([#513](https://github.com/sqlstack-io/sqlbabel/issues/513)) ([e8dc6da](https://github.com/sqlstack-io/sqlbabel/commit/e8dc6da34c09a6d76a02a861cbba79d4015a310e))
* **coverage:** credit a function form only when its argument count fits ([#495](https://github.com/sqlstack-io/sqlbabel/issues/495)) ([cc44321](https://github.com/sqlstack-io/sqlbabel/commit/cc44321f98f1365ef8c08b21083859894fa0454e))
* **coverage:** measure Snowflake cases on their own query, without the shared input fixture ([#503](https://github.com/sqlstack-io/sqlbabel/issues/503)) ([b3150f1](https://github.com/sqlstack-io/sqlbabel/commit/b3150f1db5e38c8ef78cf89e5ca1f6ac60bdd773))
* **coverage:** require constructs on every cited_forms group ([#526](https://github.com/sqlstack-io/sqlbabel/issues/526)) ([f522aeb](https://github.com/sqlstack-io/sqlbabel/commit/f522aeb7c441821af3062b106bff4bcfed9a2817))
* **coverage:** require the results baseline to hold the not-translatable listing ([#527](https://github.com/sqlstack-io/sqlbabel/issues/527)) ([a55b495](https://github.com/sqlstack-io/sqlbabel/commit/a55b4958da566d65be3d7a737a8d63cd8aa92666))
* **coverage:** run each dialect's obligation build on the shared modules as imported ([#528](https://github.com/sqlstack-io/sqlbabel/issues/528)) ([68fea48](https://github.com/sqlstack-io/sqlbabel/commit/68fea48d3f279f5bfd79997c4785a74906fd83fd))
* **databricks:** link each statement only to the forms it writes ([#492](https://github.com/sqlstack-io/sqlbabel/issues/492)) ([760c223](https://github.com/sqlstack-io/sqlbabel/commit/760c22317b7766354680c44e1f4b6457b7452950))
* **duckdb:** check that the committed obligations and pinned cases are what the build writes ([#517](https://github.com/sqlstack-io/sqlbabel/issues/517)) ([b4b4033](https://github.com/sqlstack-io/sqlbabel/commit/b4b403311985049cfb9d1de72b8a3c7b668778ac))
* **duckdb:** read the documented lowercase true and false as literal words ([#523](https://github.com/sqlstack-io/sqlbabel/issues/523)) ([d0d4e82](https://github.com/sqlstack-io/sqlbabel/commit/d0d4e823ce82b27090c8089ea219de72f7b23af4))
* **postgres:** check that the committed obligations and pinned cases are what the build writes ([#516](https://github.com/sqlstack-io/sqlbabel/issues/516)) ([629d853](https://github.com/sqlstack-io/sqlbabel/commit/629d8535d0f447694524930327fb27a3af072cd9))
* **snowflake:** fill the external function's COMPRESSION with a documented keyword ([#522](https://github.com/sqlstack-io/sqlbabel/issues/522)) ([5506afc](https://github.com/sqlstack-io/sqlbabel/commit/5506afca26f77564ad805ce4407837629adb74e9))
* **sqlite:** check that the committed obligations and pinned cases are what the build writes ([#515](https://github.com/sqlstack-io/sqlbabel/issues/515)) ([fd7c96a](https://github.com/sqlstack-io/sqlbabel/commit/fd7c96a40e61b8c1fcb173287fa1dc4bbc3d2519))

## [0.54.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.53.0...v0.54.0) (2026-12-05)


### Features

* **databricks:** raise the recorded errors of an existing schema or function and a missing function ([#490](https://github.com/sqlstack-io/sqlbabel/issues/490)) ([a4d1612](https://github.com/sqlstack-io/sqlbabel/commit/a4d161285a696521710d95c133757ca53364a1bf))

## [0.53.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.52.0...v0.53.0) (2026-12-05)


### Features

* **postgres:** convert string_agg of bytea through its hex digits ([#489](https://github.com/sqlstack-io/sqlbabel/issues/489)) ([67f9caf](https://github.com/sqlstack-io/sqlbabel/commit/67f9caff4b84db928302d9bdc12e8110f2062e6f))


### Bug Fixes

* **coverage:** fail the measure on missing or stale link sign-offs ([#491](https://github.com/sqlstack-io/sqlbabel/issues/491)) ([7c2138c](https://github.com/sqlstack-io/sqlbabel/commit/7c2138c025a55b92a24a49afa952f528b3b2885d))

## [0.52.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.51.0...v0.52.0) (2026-12-05)


### Features

* **databricks:** convert the recorded catalog, listing, session and rejected statements ([#483](https://github.com/sqlstack-io/sqlbabel/issues/483)) ([0c7c7e1](https://github.com/sqlstack-io/sqlbabel/commit/0c7c7e134b491a7e8603c078045edab8ae4fd7a4))


### Bug Fixes

* **coverage:** credit PostgreSQL STRING_AGG by overload and key numeric negation ([#484](https://github.com/sqlstack-io/sqlbabel/issues/484)) ([fcdea22](https://github.com/sqlstack-io/sqlbabel/commit/fcdea226b46419aec3f24269ac877ed91e5f1eeb))

## [0.51.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.50.1...v0.51.0) (2026-12-05)


### Features

* **sqlite:** key the documented forms a SQLite statement writes and mark AUTOINCREMENT not translatable ([#482](https://github.com/sqlstack-io/sqlbabel/issues/482)) ([e34184f](https://github.com/sqlstack-io/sqlbabel/commit/e34184f6e35a0f0e014eb207c77c942502bc361c))

## [0.50.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.50.0...v0.50.1) (2026-12-05)


### Bug Fixes

* **coverage:** credit PostgreSQL no-overload errors and charge refusals only to the forms their calls fit ([#479](https://github.com/sqlstack-io/sqlbabel/issues/479)) ([6e58a73](https://github.com/sqlstack-io/sqlbabel/commit/6e58a733e4d99e376e9ca38b0f597604f7d7a910))

## [0.50.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.49.2...v0.50.0) (2026-12-05)


### Features

* **bigquery:** verify the first batch of BigQuery syntax forms against a baseline ([#470](https://github.com/sqlstack-io/sqlbabel/issues/470)) ([24a9e9f](https://github.com/sqlstack-io/sqlbabel/commit/24a9e9fd6fd24e618a256a5420c890b425254b38))


### Bug Fixes

* **databricks:** refuse a GROUP BY function key as itself before the SELECT list reads its column ([#477](https://github.com/sqlstack-io/sqlbabel/issues/477)) ([c57b2f8](https://github.com/sqlstack-io/sqlbabel/commit/c57b2f8ffc3f5d37ea0604191ad5e3c0f0e868b1))
* **snowflake:** compare VARIANTs whose typed leaves are one kind by their text ([#476](https://github.com/sqlstack-io/sqlbabel/issues/476)) ([7419e62](https://github.com/sqlstack-io/sqlbabel/commit/7419e623a23a4ec1efe1fc40624e00dca0d7d134))

## [0.49.2](https://github.com/sqlstack-io/sqlbabel/compare/v0.49.1...v0.49.2) (2026-12-05)


### Bug Fixes

* **snowflake:** hold NaN and the infinities of a FLOAT in a VARIANT ([#473](https://github.com/sqlstack-io/sqlbabel/issues/473)) ([04a61b2](https://github.com/sqlstack-io/sqlbabel/commit/04a61b2c41533a192f8eef44e3f16dfbcf6bc772))
* **snowflake:** keep a text = NUMBER join key hash-joinable ([#465](https://github.com/sqlstack-io/sqlbabel/issues/465)) ([8c38082](https://github.com/sqlstack-io/sqlbabel/commit/8c380829029ad285f45ae3cf1340685c1c2acc0f))

## [0.49.1](https://github.com/sqlstack-io/sqlbabel/compare/v0.49.0...v0.49.1) (2026-12-04)


### Bug Fixes

* **snowflake:** convert the word boundary \b in REGEXP_LIKE and RLIKE ([#467](https://github.com/sqlstack-io/sqlbabel/issues/467)) ([1f3ba4b](https://github.com/sqlstack-io/sqlbabel/commit/1f3ba4b2cddd49fa30b74f7d6c53429a2b5aa3fa))

## [0.49.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.48.0...v0.49.0) (2026-12-04)


### Features

* **coverage:** a cited case must reach its obligation's form ([#463](https://github.com/sqlstack-io/sqlbabel/issues/463)) ([a8fe839](https://github.com/sqlstack-io/sqlbabel/commit/a8fe839ce08823f81224933eaed61fe8c8254aab))


### Bug Fixes

* **coverage:** require a reason when an adopted row replaces a judged case ([#464](https://github.com/sqlstack-io/sqlbabel/issues/464)) ([608a5a2](https://github.com/sqlstack-io/sqlbabel/commit/608a5a2606e14b0f565ca21c1436b40bd3c9ee73))
* **evidence:** judge an existing and a missing catalog object as their own error kinds ([#462](https://github.com/sqlstack-io/sqlbabel/issues/462)) ([f5494dc](https://github.com/sqlstack-io/sqlbabel/commit/f5494dc713d430a8d7b9461a2c28d08f936776f9))

## [0.48.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.47.0...v0.48.0) (2026-12-04)


### ⚠ BREAKING CHANGES

* **sqlite:** [allow] random, uuid and sequences are errors; delete the keys.

### Features

* **check:** report a PostgreSQL qualifier naming no FROM item as SBL0348 ([#413](https://github.com/sqlstack-io/sqlbabel/issues/413)) ([cd0d271](https://github.com/sqlstack-io/sqlbabel/commit/cd0d271dea668268451b84e455f8f95bfb782c7c))
* **check:** report PostgreSQL and SQLite rules by registered code ([#412](https://github.com/sqlstack-io/sqlbabel/issues/412)) ([08f352a](https://github.com/sqlstack-io/sqlbabel/commit/08f352abd80f157e7c4c1cbccbab3294087d8a00))
* **coverage:** credit a rejection whose blocking valid cases are signed convert refusals ([#419](https://github.com/sqlstack-io/sqlbabel/issues/419)) ([ed2ff59](https://github.com/sqlstack-io/sqlbabel/commit/ed2ff59a4311790f4096090effaf3c13d3ba6cab))
* **coverage:** derive the keyword options inside named grammar definitions ([#442](https://github.com/sqlstack-io/sqlbabel/issues/442)) ([8cad5c6](https://github.com/sqlstack-io/sqlbabel/commit/8cad5c6f8d10e1bd3b1e079a7a4965d962003e6f))
* **coverage:** fail check-syntax on gains the baseline does not claim ([#461](https://github.com/sqlstack-io/sqlbabel/issues/461)) ([57ed43d](https://github.com/sqlstack-io/sqlbabel/commit/57ed43d6602ab4974273a358689820a1c658b9bd))
* **databricks:** convert NULL operands, typed function forms and session-zone time reads from the 2026.47 recordings ([#420](https://github.com/sqlstack-io/sqlbabel/issues/420)) ([0bade45](https://github.com/sqlstack-io/sqlbabel/commit/0bade4532065f1b07ed21ac567934a3259280830))
* **databricks:** convert schema, SQL function, CLONE, INSERT REPLACE and EXECUTE IMMEDIATE effect statements ([#450](https://github.com/sqlstack-io/sqlbabel/issues/450)) ([0a1ba96](https://github.com/sqlstack-io/sqlbabel/commit/0a1ba9688ecb591820b2b3b8ef7f79df14d3c3b3))
* **databricks:** record Databricks SQL 2026.47 keyword-option receipts and settle the refused options ([#446](https://github.com/sqlstack-io/sqlbabel/issues/446)) ([8c1720f](https://github.com/sqlstack-io/sqlbabel/commit/8c1720fda577aaed4d3ade59fdcc4b7d7629d8c8))
* **databricks:** widen the effect allow-list to the case's own sessions, caches, catalogs, descriptions, materialized views and Hive tables ([#452](https://github.com/sqlstack-io/sqlbabel/issues/452)) ([446bccf](https://github.com/sqlstack-io/sqlbabel/commit/446bccf2ec19978b45c6b946cd5e97638ed8125f))
* **evidence:** adopt the orphaned reject receipts with a reason each and record PostgreSQL's raw-parser refusals ([#457](https://github.com/sqlstack-io/sqlbabel/issues/457)) ([ab607af](https://github.com/sqlstack-io/sqlbabel/commit/ab607af69b70bb0f52e70527b04553e030cb4fd2))
* **evidence:** check the fixture-schema defaults a session profile names against the recorded session defaults ([#451](https://github.com/sqlstack-io/sqlbabel/issues/451)) ([e58e533](https://github.com/sqlstack-io/sqlbabel/commit/e58e533f0907cffa677ddeaa7cdc4ab1e890786f))
* **evidence:** record the rows Databricks SHOW and DESCRIBE statements return, under the case's own names ([#430](https://github.com/sqlstack-io/sqlbabel/issues/430)) ([043fbee](https://github.com/sqlstack-io/sqlbabel/commit/043fbeec6b5c868e5e62ea30c106d31b337cb441))
* **evidence:** widen Databricks effect cases to schema options, settings, functions and nested statements ([#438](https://github.com/sqlstack-io/sqlbabel/issues/438)) ([889b058](https://github.com/sqlstack-io/sqlbabel/commit/889b05844ab19c74e8e8f6690d34380c2850cd7b))
* **postgres:** convert geometric types, money and "char", measured against 18.6 ([#443](https://github.com/sqlstack-io/sqlbabel/issues/443)) ([d8920ca](https://github.com/sqlstack-io/sqlbabel/commit/d8920ca80ac0d01bc850f2ee4cfff6dc01c36309))
* **postgres:** convert JSON, arrays, enums, template readers and numeric text, measured against 18.6 ([#439](https://github.com/sqlstack-io/sqlbabel/issues/439)) ([01516c6](https://github.com/sqlstack-io/sqlbabel/commit/01516c68c5777b0579085f43518f7d98b337c291))
* **postgres:** convert network and range types, measured against 18.6 ([#447](https://github.com/sqlstack-io/sqlbabel/issues/447)) ([d1fae04](https://github.com/sqlstack-io/sqlbabel/commit/d1fae0443096fc16da34bdf9d984a03c07800f9a))
* **postgres:** convert text search, XML, snapshots, oid, JSON_TABLE and script state, measured against 18.6 ([#449](https://github.com/sqlstack-io/sqlbabel/issues/449)) ([3cc3706](https://github.com/sqlstack-io/sqlbabel/commit/3cc3706ebdc6ff570c5dc2bdfc8eaffb6bc29717))
* **postgres:** convert the last seven forms and judge the DEFERRABLE receipt ([#460](https://github.com/sqlstack-io/sqlbabel/issues/460)) ([2665ba0](https://github.com/sqlstack-io/sqlbabel/commit/2665ba023dcbc60f4afb6853600caf16eac4637c))
* **postgres:** declare the forms DuckDB has no counterpart for ([#427](https://github.com/sqlstack-io/sqlbabel/issues/427)) ([9985b4d](https://github.com/sqlstack-io/sqlbabel/commit/9985b4d189bf4bfd7eee0591e478ca903c5e5f1e))
* **postgres:** translate DuckDB-equivalent functions, effects and wide numerics ([#417](https://github.com/sqlstack-io/sqlbabel/issues/417)) ([675efb7](https://github.com/sqlstack-io/sqlbabel/commit/675efb72e3cab84f6fff5b8f744ffdcbe62035bd))


### Bug Fixes

* **convert:** keep the leading zero of a decimal whose precision equals its scale as text ([#414](https://github.com/sqlstack-io/sqlbabel/issues/414)) ([779a752](https://github.com/sqlstack-io/sqlbabel/commit/779a7525e2eac7c520b82243a88f9a22819f43b8))
* **coverage:** credit function forms only from calls of their shape and overload ([#456](https://github.com/sqlstack-io/sqlbabel/issues/456)) ([3adbe40](https://github.com/sqlstack-io/sqlbabel/commit/3adbe405f6fd50dd8d4fd33afffe54166fd47d02))
* **coverage:** keep each Databricks translation obligation's id when cases are added ([#422](https://github.com/sqlstack-io/sqlbabel/issues/422)) ([823b22c](https://github.com/sqlstack-io/sqlbabel/commit/823b22c7785c34902144fe92b36a1a9eadb2291a))
* **coverage:** keep each PostgreSQL and SQLite translation obligation's id when cases are added ([#425](https://github.com/sqlstack-io/sqlbabel/issues/425)) ([b42851b](https://github.com/sqlstack-io/sqlbabel/commit/b42851bf4431dd3862f3e17936d438160c04de20))
* **coverage:** keep loud Databricks obligation ids stable when a case of another type is added ([#426](https://github.com/sqlstack-io/sqlbabel/issues/426)) ([cc481d4](https://github.com/sqlstack-io/sqlbabel/commit/cc481d4671f83a8469259276cd5ddf8647f0476e))
* **coverage:** refuse a published receipt whose basis names a query id ([#440](https://github.com/sqlstack-io/sqlbabel/issues/440)) ([b24633c](https://github.com/sqlstack-io/sqlbabel/commit/b24633c8f2de4f01c89aad9dd14327466898b8b6))
* **databricks-syntax:** parse SHOW ALL FUNCTIONS ([#441](https://github.com/sqlstack-io/sqlbabel/issues/441)) ([d11b7f1](https://github.com/sqlstack-io/sqlbabel/commit/d11b7f1f3caa68f70d504b1ee2458634252883a6))
* **databricks:** name each effect statement's refusal by its own form ([#458](https://github.com/sqlstack-io/sqlbabel/issues/458)) ([17f44ee](https://github.com/sqlstack-io/sqlbabel/commit/17f44eef2631670374318af1ba291efbfb46f5f2))
* **databricks:** parse MSCK REPAIR of every object and FSCK's VERIFY modes ([#444](https://github.com/sqlstack-io/sqlbabel/issues/444)) ([7bd8fd6](https://github.com/sqlstack-io/sqlbabel/commit/7bd8fd6106fc04622af92e3ac942b599b0c231a7))
* **databricks:** refuse the parse-stage leniencies, key NTZ casts apart, and name effect refusals by their own statement ([#453](https://github.com/sqlstack-io/sqlbabel/issues/453)) ([691a446](https://github.com/sqlstack-io/sqlbabel/commit/691a446c4f00d3008bb45820ee8b574acfb75836))
* **databricks:** refuse the spellings the warehouse refuses at parse and fail on a removed reject case ([#448](https://github.com/sqlstack-io/sqlbabel/issues/448)) ([790bbc3](https://github.com/sqlstack-io/sqlbabel/commit/790bbc36adf9cbcd8e11f709ab62169a6f5a6b0a))
* **evidence:** pin each dialect's evidence on its own ([#429](https://github.com/sqlstack-io/sqlbabel/issues/429)) ([60452f1](https://github.com/sqlstack-io/sqlbabel/commit/60452f10a5f0b3537626e926204571d09fa434f4))
* **evidence:** publish only the SHA-256 of a receipt's query id ([#436](https://github.com/sqlstack-io/sqlbabel/issues/436)) ([bcb357f](https://github.com/sqlstack-io/sqlbabel/commit/bcb357ffa31934cecae4f5a2ac0d628a0ce9f3e2))
* **postgres:** accept the row values, bytea calls and N'...' constants PostgreSQL accepts ([#410](https://github.com/sqlstack-io/sqlbabel/issues/410)) ([c43e262](https://github.com/sqlstack-io/sqlbabel/commit/c43e262dbb1c9fa2465d00cfb97942e02e3a8201))
* **postgres:** narrow the numeric operator, row constructor, field selection and ADD USING INDEX form links ([#454](https://github.com/sqlstack-io/sqlbabel/issues/454)) ([ae32948](https://github.com/sqlstack-io/sqlbabel/commit/ae32948c603e993f0411fc1a5cdd71d6481e9297))
* **postgres:** read cidr, inet and MAC address text as PostgreSQL does, order inet and cidr, and raise 22003 on network overflow ([#455](https://github.com/sqlstack-io/sqlbabel/issues/455)) ([5932a06](https://github.com/sqlstack-io/sqlbabel/commit/5932a06e2a416741b15fd087b471c08e0c1b6ce0))
* **snowflake-syntax:** keep the commas Snowflake reads in the tree ([#407](https://github.com/sqlstack-io/sqlbabel/issues/407)) ([2e9db85](https://github.com/sqlstack-io/sqlbabel/commit/2e9db85aaa91890997611e266cb39c6f59170bf6))
* **snowflake-syntax:** keep the tokens Snowflake trees dropped and refuse two recorded commas ([#418](https://github.com/sqlstack-io/sqlbabel/issues/418)) ([d52f7b6](https://github.com/sqlstack-io/sqlbabel/commit/d52f7b68c18d47ec02cc48917f031f39992b5bbb))
* **snowflake-syntax:** refuse the spellings and commas Snowflake recorded as errors ([#411](https://github.com/sqlstack-io/sqlbabel/issues/411)) ([70a7bb9](https://github.com/sqlstack-io/sqlbabel/commit/70a7bb9e95558ced57e87c3374130b9d49084820))
* **sqlite:** keep declared types as stored and settle the remaining PostgreSQL folds by receipt ([#402](https://github.com/sqlstack-io/sqlbabel/issues/402)) ([baa190f](https://github.com/sqlstack-io/sqlbabel/commit/baa190f5d65b72f5cd61b7ef300c7138d5261fa6))
* **sqlite:** stop refusing an undefined window in code SQLite never compiles ([#409](https://github.com/sqlstack-io/sqlbabel/issues/409)) ([820ae50](https://github.com/sqlstack-io/sqlbabel/commit/820ae50f584201c20a5112d5f9474781b333b7b1))

## [0.47.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.46.0...v0.47.0) (2026-12-02)


### ⚠ BREAKING CHANGES

* **syntax:** [allow] random, uuid and sequences are errors; delete the keys.

### Features

* **postgres:** refuse what PostgreSQL refuses at compile time without a schema ([#406](https://github.com/sqlstack-io/sqlbabel/issues/406)) ([3ec9d25](https://github.com/sqlstack-io/sqlbabel/commit/3ec9d2536061f9c2da4515c2601d05972f3d0a88))


### Bug Fixes

* **databricks-evidence:** refuse an effect case that passes options to a relation ([#403](https://github.com/sqlstack-io/sqlbabel/issues/403)) ([6f2c4dc](https://github.com/sqlstack-io/sqlbabel/commit/6f2c4dc3d8549f0447002e003ba395880e1f0f51))
* **snowflake-syntax:** refuse the stray and dropped commas Snowflake refuses ([#399](https://github.com/sqlstack-io/sqlbabel/issues/399)) ([eeb5e06](https://github.com/sqlstack-io/sqlbabel/commit/eeb5e06c9f9da051cb3410beead1fa88b2edf8c5))
* **syntax:** keep in the PostgreSQL, SQLite and DuckDB written trees what their engines tell apart ([#398](https://github.com/sqlstack-io/sqlbabel/issues/398)) ([3b9a641](https://github.com/sqlstack-io/sqlbabel/commit/3b9a641f65688e1427ff5d98a9acdff359bcee3e))

## [0.46.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.45.0...v0.46.0) (2026-12-01)


### Features

* **databricks-syntax:** keep owners, field paths, relation options and IDENTIFIER clauses in trees, and score Runtime-only positives ([#387](https://github.com/sqlstack-io/sqlbabel/issues/387)) ([ec80052](https://github.com/sqlstack-io/sqlbabel/commit/ec8005236e3091d54ada44123ec2f185ec3daa38))

## [0.45.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.44.0...v0.45.0) (2026-12-01)


### Features

* **sqlite:** refuse what SQLite refuses at compile time without a schema ([#380](https://github.com/sqlstack-io/sqlbabel/issues/380)) ([a5a5a28](https://github.com/sqlstack-io/sqlbabel/commit/a5a5a289c70203923812dfc564c69bba1e5a7cb2))


### Bug Fixes

* **databricks:** refuse a DEFAULT value after a script sets a zone other than UTC ([#384](https://github.com/sqlstack-io/sqlbabel/issues/384)) ([061259e](https://github.com/sqlstack-io/sqlbabel/commit/061259eb62eb3a5c5ed07448f8fc96626ac5cc79))
* **databricks:** refuse statements reading times after a script sets a zone other than UTC ([#381](https://github.com/sqlstack-io/sqlbabel/issues/381)) ([39986d6](https://github.com/sqlstack-io/sqlbabel/commit/39986d66f8c91f37de639d0e7a2d9c579386425e))
* **postgres-syntax:** generate function cases that use each form as its page documents ([#378](https://github.com/sqlstack-io/sqlbabel/issues/378)) ([72fadd2](https://github.com/sqlstack-io/sqlbabel/commit/72fadd26b8b64e67c16aa01fc306a2e183a55a29))
* **postgres-syntax:** keep the keywords of SUBSTRING, POSITION, OVERLAY and TRIM in the written tree ([#389](https://github.com/sqlstack-io/sqlbabel/issues/389)) ([f18c658](https://github.com/sqlstack-io/sqlbabel/commit/f18c658607b7e2e1895786a108c44b1ba178fe6b))
* **rebound-reviews:** refuse a re-bind whose form had changes requested since its last approval ([#388](https://github.com/sqlstack-io/sqlbabel/issues/388)) ([840dbbe](https://github.com/sqlstack-io/sqlbabel/commit/840dbbe0b1cd930bedd4809199a874efec46dbc3))
* **snowflake-syntax:** refuse an ALTER SESSION SET item the parser cannot read instead of looping forever ([#390](https://github.com/sqlstack-io/sqlbabel/issues/390)) ([6aebe1f](https://github.com/sqlstack-io/sqlbabel/commit/6aebe1f970d0716ef306cb1440c35c6229d263e9))

## [0.44.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.43.0...v0.44.0) (2026-12-01)


### ⚠ BREAKING CHANGES

* **sqlite-syntax:** [allow] random, uuid and sequences are errors; delete the keys.
* with --dialect databricks, postgres or sqlite, --strict and [allow] now refuse known differences, [allow] must name that dialect's known differences, and --session takes only declared parameters.

### Features

* **databricks:** convert structs and VARIANT, and refuse a NULL operand beside one that can raise ([#371](https://github.com/sqlstack-io/sqlbabel/issues/371)) ([f2d0f00](https://github.com/sqlstack-io/sqlbabel/commit/f2d0f005e47b2239e04fdb1c27717f2e9d4f3796))
* **postgres:** translate DDL, DML, session and utility forms to DuckDB ([#364](https://github.com/sqlstack-io/sqlbabel/issues/364)) ([65769a4](https://github.com/sqlstack-io/sqlbabel/commit/65769a4ac70675feffd8624ba62881b77eefe493))
* **syntax-coverage:** record PostgreSQL syntax receipts on the image pinned by digest ([#375](https://github.com/sqlstack-io/sqlbabel/issues/375)) ([0d6b9d7](https://github.com/sqlstack-io/sqlbabel/commit/0d6b9d769ce1c17d3c8637d8f0068e40ae30221c))


### Bug Fixes

* **coverage:** a pending statement counts as refused against every form it keys ([#372](https://github.com/sqlstack-io/sqlbabel/issues/372)) ([bba09ad](https://github.com/sqlstack-io/sqlbabel/commit/bba09ad3d4708e5c30b4df3a54c2c8c0ff03cf82))
* **databricks:** refuse any call or VALUES cell with a NULL argument beside one that can raise ([#376](https://github.com/sqlstack-io/sqlbabel/issues/376)) ([9eab414](https://github.com/sqlstack-io/sqlbabel/commit/9eab414b5104530e43107156153d7cce210c2dcf))
* honour --strict, [allow] and --session for every source dialect ([#366](https://github.com/sqlstack-io/sqlbabel/issues/366)) ([f85c186](https://github.com/sqlstack-io/sqlbabel/commit/f85c18625dc8f569425d97c235e4ee84389eada4))
* **sqlite-syntax:** parse every documented SQLite statement into trees and check that each declared divergence is reached ([#374](https://github.com/sqlstack-io/sqlbabel/issues/374)) ([f7ba0fa](https://github.com/sqlstack-io/sqlbabel/commit/f7ba0fa1ff3845789142a3ce0a2c9b6461392ab0))

## [0.43.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.42.0...v0.43.0) (2026-12-01)


### Features

* **coverage:** charge a within-ULP match only to the forms its tolerance reaches ([#361](https://github.com/sqlstack-io/sqlbabel/issues/361)) ([b615ee9](https://github.com/sqlstack-io/sqlbabel/commit/b615ee933eee746a0533975795c4c30857abffe7))
* **databricks:** meet the type combinations declared divergences set aside ([#359](https://github.com/sqlstack-io/sqlbabel/issues/359)) ([f9a9d36](https://github.com/sqlstack-io/sqlbabel/commit/f9a9d3698ff069e185297be358428042abdf9e8d))
* **evidence:** check clock cases between the engines' own clock readings ([#358](https://github.com/sqlstack-io/sqlbabel/issues/358)) ([44871c9](https://github.com/sqlstack-io/sqlbabel/commit/44871c9b9ad4fd24df65a687bfb4d9f08196eab3))
* **snowflake:** convert ANY_VALUE to any of its group's values, verified by group membership ([#362](https://github.com/sqlstack-io/sqlbabel/issues/362)) ([2c146f0](https://github.com/sqlstack-io/sqlbabel/commit/2c146f0bcaf1883249d09b2262ce478837f32178))

## [0.42.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.41.0...v0.42.0) (2026-11-30)


### Features

* **coverage:** credit shell forms only from their cited cases ([#353](https://github.com/sqlstack-io/sqlbabel/issues/353)) ([28c5888](https://github.com/sqlstack-io/sqlbabel/commit/28c5888d9f5296b8707c45906ea1d995addccd18))
* **databricks:** convert VAR_POP, VAR_SAMP, STDDEV_SAMP and STDDEV_POP within Databricks's own spread ([#352](https://github.com/sqlstack-io/sqlbabel/issues/352)) ([7ca7e82](https://github.com/sqlstack-io/sqlbabel/commit/7ca7e82d9bd3e873ffc29f8dd0095fd67d7b651d))

## [0.41.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.40.0...v0.41.0) (2026-11-30)


### Features

* **databricks:** convert more functions, collations, GROUP BY positions and pipelines ([#344](https://github.com/sqlstack-io/sqlbabel/issues/344)) ([14ea156](https://github.com/sqlstack-io/sqlbabel/commit/14ea156e5c19115da2e7ae014b3c868a0e823e83))


### Bug Fixes

* **blocks:** refuse a requested bind check when built without DuckDB ([#347](https://github.com/sqlstack-io/sqlbabel/issues/347)) ([45ee8bf](https://github.com/sqlstack-io/sqlbabel/commit/45ee8bf060709d60cd3c47cc71193337499e5e09))
* **convert:** resolve qualified calls to project functions ([#343](https://github.com/sqlstack-io/sqlbabel/issues/343)) ([156d4a2](https://github.com/sqlstack-io/sqlbabel/commit/156d4a20e3f0a78c5ab4a93226ed69565b4f25a5))
* **sqlite:** convert bound parameters with --bind and bindings ([#348](https://github.com/sqlstack-io/sqlbabel/issues/348)) ([b1dbe70](https://github.com/sqlstack-io/sqlbabel/commit/b1dbe70e28cb8250d7134965b521bee09c1bfd8d))

## [0.40.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.39.0...v0.40.0) (2026-11-30)


### Features

* **sqlite:** translate RETURNING, bound parameters, collations, CHECK changes and integer overflow ([#341](https://github.com/sqlstack-io/sqlbabel/issues/341)) ([3d1bf15](https://github.com/sqlstack-io/sqlbabel/commit/3d1bf1571fe0e0e85917a6dced52ac9b2e86bf3a))

## [0.39.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.38.0...v0.39.0) (2026-11-30)


### Features

* **coverage:** catalogue ClickHouse documented syntax and record it on ClickHouse 26.1 ([#333](https://github.com/sqlstack-io/sqlbabel/issues/333)) ([443d26c](https://github.com/sqlstack-io/sqlbabel/commit/443d26c1a7e329bf85bd743dc843036c39c1eb8d))
* **databricks:** convert IP, array, aggregate, date and raised-error functions ([#337](https://github.com/sqlstack-io/sqlbabel/issues/337)) ([00b2bd3](https://github.com/sqlstack-io/sqlbabel/commit/00b2bd318c20014cf22a6b5bcd727ebecf3152cb))
* **python:** export register_functions for running converted SQL that calls project Python functions ([#339](https://github.com/sqlstack-io/sqlbabel/issues/339)) ([b1fe6f3](https://github.com/sqlstack-io/sqlbabel/commit/b1fe6f3cc68ac1dec4ebfb90b92971f5cc30f4b1))

## [0.38.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.37.0...v0.38.0) (2026-11-30)


### Features

* **databricks:** record and convert DDL, DML and session effects ([#335](https://github.com/sqlstack-io/sqlbabel/issues/335)) ([26545d0](https://github.com/sqlstack-io/sqlbabel/commit/26545d0d2e85cbd5209017b00ca246b4cbc9e405))

## [0.37.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.36.0...v0.37.0) (2026-11-30)


### Features

* **sqlite:** convert SQLite JSON, dates, printf and DDL, DML and transaction statements ([c82dfc9](https://github.com/sqlstack-io/sqlbabel/commit/c82dfc9452e2b091e81351ff4b02806780ae23dc))

## [0.36.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.35.0...v0.36.0) (2026-11-29)


### Features

* **convert:** convert more Databricks functions, generators and grammar forms ([270c669](https://github.com/sqlstack-io/sqlbabel/commit/270c6697fc9ea687c7ae34dd9fe78edce866d401))

## [0.35.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.34.0...v0.35.0) (2026-11-29)


### Features

* **coverage:** link grammar forms through their own obligations ([f023833](https://github.com/sqlstack-io/sqlbabel/commit/f023833b7c5290fc6798506abc6647bf24b8a0df))
* **sqlite:** convert SQLite aggregates, windows, CTEs, joins, subqueries and compound selects ([110b90b](https://github.com/sqlstack-io/sqlbabel/commit/110b90b9f37f9cb6523abd1997cfc1ef491b8049))

## [0.34.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.33.0...v0.34.0) (2026-11-29)


### Features

* **postgres:** record and convert DDL, DML and session effects with effect receipts ([34d05c8](https://github.com/sqlstack-io/sqlbabel/commit/34d05c887bdc65192769ae492e521f5a0b1fe261))

## [0.33.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.32.0...v0.33.0) (2026-11-29)


### Features

* **convert:** convert Databricks query forms ([850cbf6](https://github.com/sqlstack-io/sqlbabel/commit/850cbf6dbd93d9dad944f7ac964019ae6951e2b6))

## [0.32.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.31.0...v0.32.0) (2026-11-29)


### Features

* **sqlite:** convert SQLite numbers, scalar functions, operators and casts ([b3674db](https://github.com/sqlstack-io/sqlbabel/commit/b3674dbe1af9e26928d82aa9a4432e91c267bda3))

## [0.31.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.30.0...v0.31.0) (2026-11-29)


### Features

* **convert:** convert Databricks collections, maps, lambdas, JSON, URLs and Jaro-Winkler ([29fce6a](https://github.com/sqlstack-io/sqlbabel/commit/29fce6a3ba102bc2b218f2d296bc5be5110de281))
* **convert:** convert Databricks dates, times, intervals and windows ([e37e8c5](https://github.com/sqlstack-io/sqlbabel/commit/e37e8c52f71d018298184bb1546d2f419cfd66f7))
* **postgres:** convert JSON, arrays, rows and subqueries ([6af90ae](https://github.com/sqlstack-io/sqlbabel/commit/6af90aee33c8131d23ec0c403d66110e12624a2e))
* **postgres:** convert PostgreSQL dates, times, aggregates and windows ([d99ec0f](https://github.com/sqlstack-io/sqlbabel/commit/d99ec0f0e3083966465b9f463d855939a234b8ae))

## [0.30.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.29.0...v0.30.0) (2026-11-29)


### Features

* **convert:** convert Databricks numbers, statistics and operators ([67ac8e3](https://github.com/sqlstack-io/sqlbabel/commit/67ac8e3eb80638771afa261bced094763352a51e))
* **convert:** Databricks strings, encodings and number formats ([7974dcd](https://github.com/sqlstack-io/sqlbabel/commit/7974dcd4f533ae1f7e984cb96773b4929ff2913c))
* **postgres:** convert PostgreSQL strings, bytea and pattern matching ([2002eae](https://github.com/sqlstack-io/sqlbabel/commit/2002eaed26f446d1c81a05dcc7281e34d27f2807))


### Bug Fixes

* **convert:** keep TYPEOF of an aggregate from returning a row per input row ([67ac8e3](https://github.com/sqlstack-io/sqlbabel/commit/67ac8e3eb80638771afa261bced094763352a51e))

## [0.29.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.28.0...v0.29.0) (2026-11-28)


### Features

* **databricks:** convert FROM_UTC_TIMESTAMP, TO_UTC_TIMESTAMP and CONVERT_TIMEZONE for zones at offset zero ([635b4d0](https://github.com/sqlstack-io/sqlbabel/commit/635b4d06ccd29726f89eecef30b3f83a32d84a87))
* **databricks:** convert MAKE_DT_INTERVAL, MAKE_YM_INTERVAL, MAKE_INTERVAL and TRY_MAKE_INTERVAL ([a853515](https://github.com/sqlstack-io/sqlbabel/commit/a8535150b0245ec49f8eb74d4d9f531377dfcfab))
* **databricks:** convert PARSE_TIMESTAMP and TRY_PARSE_TIMESTAMP without a format ([ddf51e0](https://github.com/sqlstack-io/sqlbabel/commit/ddf51e0ce68c74abfc51365da4780214c033f1fb))
* **databricks:** convert TIME_FROM_*, TO_TIME, TRY_TO_TIME and TO_UNIX_TIMESTAMP ([b937d29](https://github.com/sqlstack-io/sqlbabel/commit/b937d29f272dd3ce9621d7d0e0836cc7526a203c))
* **postgres:** convert PostgreSQL numbers, operators, casts and bit strings ([0e95b4b](https://github.com/sqlstack-io/sqlbabel/commit/0e95b4b2c5e380f0f990b2ed9186b967c0d87be7))


### Bug Fixes

* **coverage:** account for TRIM ( FROM str ) in the Databricks result measure ([dddc0c4](https://github.com/sqlstack-io/sqlbabel/commit/dddc0c48e036561e8fd38c8a5b92edb3f0e7427c))
* **databricks:** cast text with a year below 1000 to DATE ([37b3b20](https://github.com/sqlstack-io/sqlbabel/commit/37b3b20b319ef9a08d0d840e99d134c8e08070d6))
* **databricks:** close interval, decimal-seconds, zone and TIME rounding gaps ([d2a6320](https://github.com/sqlstack-io/sqlbabel/commit/d2a63200b85887cdfc398c749595f3816d68fc8f))
* **databricks:** hold forms whose layout review asks for changes from the formatter ([c2c367f](https://github.com/sqlstack-io/sqlbabel/commit/c2c367f1ac36082a03c96a03d0e264c64de4ba05))

## [0.28.0](https://github.com/sqlstack-io/sqlbabel/compare/v0.27.0...v0.28.0) (2026-11-28)


### ⚠ BREAKING CHANGES

* the package, module, command, config file, environment variables and diagnostic codes are renamed, with no aliases for the old names.

### Features

* **databricks-syntax:** tree query tags and NOT NULL on Hive CHANGE and parameters ([38b908f](https://github.com/sqlstack-io/sqlbabel/commit/38b908fa67eab303852b84949dd4855acb87df57))
* **databricks:** convert window functions and QUALIFY ([596d8f5](https://github.com/sqlstack-io/sqlbabel/commit/596d8f5f89d860e093503bf48c1c51956fad2e98))
* **databricks:** measure keyword and operator spellings as their own forms ([8f38782](https://github.com/sqlstack-io/sqlbabel/commit/8f387820f4d97e24e100b12190bee7a847c6722a))
* rename SQLQuack to SQLBabel ([02cafb4](https://github.com/sqlstack-io/sqlbabel/commit/02cafb4926a3c4aad58fd670adb25c5d3a7ee5bb))


### Bug Fixes

* **ci:** check SQL sizes against a base in an older format as against none ([297d988](https://github.com/sqlstack-io/sqlbabel/commit/297d98800922be9ced0744000ce2fcae4fb6e9c3))
* **ci:** name both formats when the SQL size growth check is skipped ([c2cf800](https://github.com/sqlstack-io/sqlbabel/commit/c2cf800185c8a631e78404f9a9188a474ec362dc))

## [0.27.0](https://github.com/sqlstack-io/sqlquack/compare/v0.26.0...v0.27.0) (2026-11-28)


### Features

* **convert:** add a Databricks dialect option ([1d2de48](https://github.com/sqlstack-io/sqlquack/commit/1d2de48b7d11a1102bc6c8c71e09829a71d792a2))
* **coverage:** sign off Databricks forms with nothing in DuckDB to translate to ([6cc8b86](https://github.com/sqlstack-io/sqlquack/commit/6cc8b86faf8291c8a11dea1a314cad34030695c6))
* **databricks:** convert CONV and DATE_FORMAT with a constant pattern ([728da59](https://github.com/sqlstack-io/sqlquack/commit/728da593170c96041278d180d62a6c1b16a6c678))
* **databricks:** convert functions whose arguments Databricks casts or narrows ([f1618a2](https://github.com/sqlstack-io/sqlquack/commit/f1618a21d0e198e55e8b992be4ddd754cee99a58))
* **databricks:** convert mixed-type IN lists and TO_DATE, TRY_TO_DATE and TO_TIMESTAMP ([f9814ab](https://github.com/sqlstack-io/sqlquack/commit/f9814ab10923b84fa139f5df6f4280526f7a8a87))
* **databricks:** convert more string, timestamp and boolean forms ([269bc8c](https://github.com/sqlstack-io/sqlquack/commit/269bc8c0b3f5c2bb008aedda363aea328e99fdaa))
* **databricks:** convert PERCENTILE_CONT and PERCENTILE_DISC WITHIN GROUP ([4ad436c](https://github.com/sqlstack-io/sqlquack/commit/4ad436c683608f46346d18bdab55d9f99c27d0f5))
* **databricks:** convert the REGEXP functions for constant patterns RE2 reads as Java does ([5abb009](https://github.com/sqlstack-io/sqlquack/commit/5abb009152f057527e310fba8aba43c7b33ca7f5))
* **databricks:** read STRING arguments and casts as Databricks casts them ([d8c1d8b](https://github.com/sqlstack-io/sqlquack/commit/d8c1d8bf2c3c82ff1ee10e74539c2313d020e438))


### Bug Fixes

* **coverage:** keep two Databricks groups unsigned until their reasons are checked ([6264c67](https://github.com/sqlstack-io/sqlquack/commit/6264c678c68529807c71c04c59e33d7f890beaac))
* **coverage:** state what two not-translatable Databricks groups call, and sign them off ([f53fd28](https://github.com/sqlstack-io/sqlquack/commit/f53fd28a05a05002e1ccdc15234821342822ac53))
* **databricks:** match what the new Databricks recordings show ([03bdd0c](https://github.com/sqlstack-io/sqlquack/commit/03bdd0c7ae1b683737468eccca4827c8f5ad465b))
* **databricks:** refuse or raise where Databricks reads the arguments differently ([4f87534](https://github.com/sqlstack-io/sqlquack/commit/4f87534e75822d888b9cb90b21c0937a58c07b9d))

## [0.26.0](https://github.com/sqlstack-io/sqlquack/compare/v0.25.1...v0.26.0) (2026-11-28)


### Features

* **coverage:** measure Databricks translation against recorded results ([d2c43cb](https://github.com/sqlstack-io/sqlquack/commit/d2c43cb8ce25917bfd1fd99f7d5bbaa0d25f90b9))
* **databricks:** translate Databricks SQL to DuckDB with fail-closed rules ([20e410b](https://github.com/sqlstack-io/sqlquack/commit/20e410bf30d8ba09c415991ffdba1ff717070506))
* **evidence:** load and verify cases recorded on Databricks SQL ([0483c16](https://github.com/sqlstack-io/sqlquack/commit/0483c16fafbf4c15ed1a2ad74d13434afdf7f1cf))

## [0.25.1](https://github.com/sqlstack-io/sqlquack/compare/v0.25.0...v0.25.1) (2026-11-27)


### Bug Fixes

* **databricks:** keep FROM-first and TABLE marks through a PIVOT pipe ([d4a9a0d](https://github.com/sqlstack-io/sqlquack/commit/d4a9a0d1206b82934166a18eb3a4252c0fbcdb38))
* **databricks:** read deferral options only where constraints document them ([3143419](https://github.com/sqlstack-io/sqlquack/commit/31434195d3ad08e47d9c74921c7a7ff3a7dedfd4))

## [0.25.0](https://github.com/sqlstack-io/sqlquack/compare/v0.24.1...v0.25.0) (2026-11-27)


### Features

* **api:** allow and allow_location on ConvertOptions ([583440b](https://github.com/sqlstack-io/sqlquack/commit/583440bc17286c638cbbca8285b8c5ead4e0b0bb))


### Bug Fixes

* **convert:** TRY_PARSE_JSON of text without brackets no longer raises list_reduce's error ([a9bd593](https://github.com/sqlstack-io/sqlquack/commit/a9bd5937f3f2d02eb9460cf4e82a1189d1d8119e))
* **overrides:** errors loading override files name the files ([aa77f06](https://github.com/sqlstack-io/sqlquack/commit/aa77f06bb03b3cc5d5a11efaf7feb4d23eecbb27))

## [0.24.1](https://github.com/sqlstack-io/sqlquack/compare/v0.24.0...v0.24.1) (2026-11-25)


### Performance Improvements

* **convert:** bind a computed SPLIT operand once in DuckDB ([01b4e4e](https://github.com/sqlstack-io/sqlquack/commit/01b4e4e759068005597e74c5e7bc1186de5388c5))
* **convert:** keep computed arguments out of DuckDB's repeating macros ([43bc619](https://github.com/sqlstack-io/sqlquack/commit/43bc6196e4a684c488a7e99e3075fe5e9b94b50b))
* **convert:** look up UPPER's multi-character mappings in two strings ([be4d4fc](https://github.com/sqlstack-io/sqlquack/commit/be4d4fc690f8328bd55f8db2b4ba51239089472d))
* **convert:** read text as FLOAT with one literal for its whitespace, numbers first ([da5adcf](https://github.com/sqlstack-io/sqlquack/commit/da5adcf21211f152024274e85f0be26e37109e83))
* **convert:** write VARIANT text through version-2 macros that escape once ([7ce81e2](https://github.com/sqlstack-io/sqlquack/commit/7ce81e27510078f45ad5cf3f40b4728a185515d0))

## [0.24.0](https://github.com/sqlstack-io/sqlquack/compare/v0.23.2...v0.24.0) (2026-11-25)


### Features

* **convert:** let callers skip DuckDB's bind check of the converted SQL ([55d45ae](https://github.com/sqlstack-io/sqlquack/commit/55d45ae660e23ee9e136bd9952d2d486bb1784f3))


### Bug Fixes

* **convert:** bind a simple CASE's computed operand once in DuckDB ([b9fd94c](https://github.com/sqlstack-io/sqlquack/commit/b9fd94cac9094abf3a315fab04b089c21d458d97))
* **convert:** cast UNION ALL literals once only in starless chains, and meet the lint rules ([dbd7784](https://github.com/sqlstack-io/sqlquack/commit/dbd778428f848d5cfd758b4f70276b4e52cfb698))
* **convert:** cast UNION ALL literals once only where items are columns ([25a7c2f](https://github.com/sqlstack-io/sqlquack/commit/25a7c2f547990061a1a9bfd711908e42561994a2))
* **convert:** slice non-ASCII Snowflake source once per parse ([f0ea8e9](https://github.com/sqlstack-io/sqlquack/commit/f0ea8e96ec1fa54055894998a7ab581fffec6d4f))


### Performance Improvements

* **convert:** list a long FLOAT variance operand once for its count and sums ([0db107f](https://github.com/sqlstack-io/sqlquack/commit/0db107f3bdc55ee130969158b7d0a66824f09ce4))
* **convert:** match a date format's groups once, drop the default frame, bind a long held cast ([c1eea2e](https://github.com/sqlstack-io/sqlquack/commit/c1eea2ebdc227b9fda3986d7f6e30425436d114a))
* **convert:** read a constant PARSE_JSON literal with json() when the fast check would ([ed93b7b](https://github.com/sqlstack-io/sqlquack/commit/ed93b7b945eb27534d8af1846a125e5e63551b18))
* **convert:** write UNION ALL branches once: names, parentheses and integer casts ([735e0fe](https://github.com/sqlstack-io/sqlquack/commit/735e0fe16dcb651e2331f5e9cc804f819a5e9004))

## [0.23.2](https://github.com/sqlstack-io/sqlquack/compare/v0.23.1...v0.23.2) (2026-11-25)


### Bug Fixes

* **convert:** keep doubling to round a quotient at result scale 37 ([7addacf](https://github.com/sqlstack-io/sqlquack/commit/7addacf97c6fc3cd8a2267f95801305d59d7df81))
* **convert:** pin variant_written_v1 by its definition statement's hash ([94eb19a](https://github.com/sqlstack-io/sqlquack/commit/94eb19a65d391cb922891ad4fcad44d67f611b74))

## [0.23.1](https://github.com/sqlstack-io/sqlquack/compare/v0.23.0...v0.23.1) (2026-11-24)


### Bug Fixes

* **syntax:** name VALUES and UNPIVOT items by their alias in query scopes ([e78032e](https://github.com/sqlstack-io/sqlquack/commit/e78032e1078597139a8f1ad4608f76f62a2a3a2e))

## [0.23.0](https://github.com/sqlstack-io/sqlquack/compare/v0.22.1...v0.23.0) (2026-11-23)


### ⚠ BREAKING CHANGES

* `sqlquack-lint` is removed; its Rules now live in SQLClean. The tokenizer moved to `sqlquack-tokenize`: `sqlquack_syntax::{LosslessToken, TokenKind, TokenizeFailure}` are now `sqlquack_tokenize::{LosslessToken, TokenKind, TokenizeFailure}`, `sqlquack_syntax::lossless::*` is `sqlquack_tokenize::lossless::*`, `sqlquack_syntax::tokens::models::{Tokenizer, TokenizerConfig}` are `sqlquack_tokenize::tokens::models::{Tokenizer, TokenizerConfig}` (also `sqlquack_tokenize::{Tokenizer, TokenizerConfig}`), and `sqlquack_syntax::tokens::main::parse_dollar_string_token` is `sqlquack_tokenize::tokens::main::parse_dollar_string_token`; depend on `sqlquack-tokenize` to use them. `sqlquack_parse::tokenize` and the token, span and dialect types (`Token`, `TokenType`, `Span`, `Dialect`, `CallMode`) keep their paths. `CallMode` gains `QueriesLocated` and `AsWrittenLocated`, `TriggerBody` gains `Statements`, and tree nodes gain position fields (for example `Lateral::alias_span`, `Select::select_span`, `BinaryOp::operator_span`), so an exhaustive match on `CallMode` or `TriggerBody`, or a struct literal of those nodes, no longer compiles. A WITH before VALUES now parses as a SELECT over the VALUES carrying the WITH.

### Features

* give located trees every position Rules need; move the tokenizer into sqlquack-tokenize; remove sqlquack-lint ([c4acfd1](https://github.com/sqlstack-io/sqlquack/commit/c4acfd1894deb8809900105b6b1b1c0c8b32e234))

## [0.22.1](https://github.com/sqlstack-io/sqlquack/compare/v0.22.0...v0.22.1) (2026-11-19)


### Bug Fixes

* **databricks:** keep a returned table's columns apart from their spacing ([b0b1471](https://github.com/sqlstack-io/sqlquack/commit/b0b1471cd342a61ce31ee39221a5932df98cf5bd))
* **databricks:** keep raw strings in path keys and resources ([f20770d](https://github.com/sqlstack-io/sqlquack/commit/f20770ddfcd0ede142dbcec49c78f3d3b6028f62))
* **duckdb:** a NATURAL join of sides sharing no column is an error ([f676760](https://github.com/sqlstack-io/sqlquack/commit/f676760ac2097ce38a628da231be13023113290d))
* **semantics:** a join condition reads only the items its engine lets it see ([59eee86](https://github.com/sqlstack-io/sqlquack/commit/59eee86478b87288875746b243cd3de651a75631))
* **semantics:** a merged join key is ambiguous beside another item's column on PostgreSQL and SQLite ([1491c39](https://github.com/sqlstack-io/sqlquack/commit/1491c39718a7bd4155d1d991ff801271be352358))
* **semantics:** check a named window's frame offsets as column references ([5226ec6](https://github.com/sqlstack-io/sqlquack/commit/5226ec6a91e26d401265159891a0b2859cbb3ec7))
* **semantics:** find a named window in any case where names fold ([922c838](https://github.com/sqlstack-io/sqlquack/commit/922c838542ca2d4df3fdde2ecf680422c9b42d75))
* **semantics:** hide a projection's own alias from the named window it reads ([069484f](https://github.com/sqlstack-io/sqlquack/commit/069484f0d506b74dc89d4effad6b9fc758fa897f))
* **semantics:** keep SQLite and BigQuery window keys from reading output aliases ([d83c2c0](https://github.com/sqlstack-io/sqlquack/commit/d83c2c06fedfde94fb3b6c3f9e1206753a50886d))
* **semantics:** report an unknown base of a window an OVER reads ([b04bf13](https://github.com/sqlstack-io/sqlquack/commit/b04bf13943f46ce61379ad0c50698eb464108489))
* **sqlite:** a projection cannot read another projection's alias ([ed2cee5](https://github.com/sqlstack-io/sqlquack/commit/ed2cee511d3016b5366bd6b432425b357b45e60e))
* **syntax:** keep a window name's quotes in OVER and WINDOW ([c418bc4](https://github.com/sqlstack-io/sqlquack/commit/c418bc4b819d494a6d3f7ce49836fe1c435825c7))


### Performance Improvements

* **semantics:** append a level's findings instead of extending with them ([2d5c958](https://github.com/sqlstack-io/sqlquack/commit/2d5c95888f367b673e773b873461f1121b51203a))
* **semantics:** append a node's findings instead of extending with them ([0a2ba35](https://github.com/sqlstack-io/sqlquack/commit/0a2ba35459fe5c2b80af000ce9db0be1dbd7522c))
* **semantics:** collect a SELECT's scope once for its structure rules ([2859752](https://github.com/sqlstack-io/sqlquack/commit/2859752543010e8bad8038e1e51c1f26cf581d74))
* **semantics:** hash scope-rule names with FxHash ([5ffe07e](https://github.com/sqlstack-io/sqlquack/commit/5ffe07edf3de849ffc002b5b46918a0ba81b3f82))
* **semantics:** look an aggregate's name up in a set ([d783426](https://github.com/sqlstack-io/sqlquack/commit/d78342663d5c086cb70aef906b5c94efa1f69c23))
* **semantics:** normalise a single-spaced ASCII type spelling in one step ([f9ad7cf](https://github.com/sqlstack-io/sqlquack/commit/f9ad7cf968378bae819a2fec1bfc93fb5af1c55c))
* **semantics:** order findings without a position map when none needs one ([d8a7ea5](https://github.com/sqlstack-io/sqlquack/commit/d8a7ea5fa420d73542d81d4d691790528f09392e))
* **semantics:** read the family of a bare type word without allocating ([8fbc3b7](https://github.com/sqlstack-io/sqlquack/commit/8fbc3b788f1220b99dcf0599982c3b6041fc7a9d))
* **semantics:** record the lower analysis instruction count ([3ce6c39](https://github.com/sqlstack-io/sqlquack/commit/3ce6c391429da21beafda478240b41c383a43606))
* **semantics:** upper-case a Snowflake identifier in place ([6395a1e](https://github.com/sqlstack-io/sqlquack/commit/6395a1e77f9f8ac611686c38592d933830a3cc79))
* **semantics:** walk a node's children without collecting them first ([edfdae5](https://github.com/sqlstack-io/sqlquack/commit/edfdae5593d6158fdd812da1349c7598136f71e5))

## [0.22.0](https://github.com/sqlstack-io/sqlquack/compare/v0.21.0...v0.22.0) (2026-11-19)


### ⚠ BREAKING CHANGES

* **lint:** lint now refuses a Postgres, BigQuery or Databricks statement whose tree nests past 512 levels, as Snowflake, DuckDB and SQLite already did, so 600 UNION ALL operands or 600 `::` casts no longer lint in those dialects.
* keep each comma item's joins with it in Postgres, Databricks, DuckDB and SQL Server
* **bigquery:** sqlquack-syntax adds Literal::RawByteString and Literal::JoinedBytes, and GrantPrincipal gains a written field, so an exhaustive match on Literal or a GrantPrincipal struct literal no longer compiles.

### Bug Fixes

* **bigquery:** keep a column's and a struct field's OPTIONS ([563407d](https://github.com/sqlstack-io/sqlquack/commit/563407d12b0b425e51296d81036a0b3597c445bf))
* **bigquery:** keep raw and adjacent pieces of bytes, typed literals and grantees ([42ce043](https://github.com/sqlstack-io/sqlquack/commit/42ce0431c5a9cb4f63a99697a824b4f5301b6a63))
* keep each comma item's joins with it in Postgres, Databricks, DuckDB and SQL Server ([65ef255](https://github.com/sqlstack-io/sqlquack/commit/65ef2556d22343d71607eab399f7d0417d4c6c95))
* **lint:** a join inside UPDATE FROM never limits the write ([2786df7](https://github.com/sqlstack-io/sqlquack/commit/2786df7d5edeba8c0e32fb205259eb2b39fb585d))
* **lint:** add the call-depth note only to refusals of SQL that calls something ([30b4ed0](https://github.com/sqlstack-io/sqlquack/commit/30b4ed0c8b84329cc22c62d5c122ca3c2feea459))
* **lint:** leave a fixture harness's empty relation out of the call depth ([f5af215](https://github.com/sqlstack-io/sqlquack/commit/f5af2154b72b2741d869751da0230a9c683154d0))
* **lint:** make max_function_call_depth the exact limit in every linted dialect ([22a2a4c](https://github.com/sqlstack-io/sqlquack/commit/22a2a4cdfd0832aebed01b85df42f2439189ed2b))
* **lint:** read cross joins and join keys inside FROM items ([9db4571](https://github.com/sqlstack-io/sqlquack/commit/9db457140547d1c387990e7c610ab108af7be3a5))
* **lint:** refuse native trees past the 512 depth ceiling, as the shared parser does ([5c7768c](https://github.com/sqlstack-io/sqlquack/commit/5c7768ccfa7a9c9625a31df4e95fb5049a5b83b0))
* list a nested USING or NATURAL key once in a star ([2ddd78a](https://github.com/sqlstack-io/sqlquack/commit/2ddd78a58436da41fea6884ca7dbb315606dc400))

## [0.21.0](https://github.com/sqlstack-io/sqlquack/compare/v0.20.0...v0.21.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **lint:** take the function-call depth limit in parse_sql
* **bigquery:** the BigQuery parser now gives Literal::JoinedString, serialized as literal_type "joined_string" with the joined value and its pieces, for adjacent string literals, where it gave one Literal::String of the joined text.

### Features

* **lint:** take the function-call depth limit in parse_sql ([4dd6098](https://github.com/sqlstack-io/sqlquack/commit/4dd60981c0fbce202fa36f6ce13eb3d040bfc0ae))


### Bug Fixes

* **bigquery:** accept a grantee written as adjacent strings ([714b00f](https://github.com/sqlstack-io/sqlquack/commit/714b00fc1a5cbc18c346a2c5e6cf297b055ca1d9))
* **bigquery:** keep the pieces of adjacent string literals ([2cd6428](https://github.com/sqlstack-io/sqlquack/commit/2cd6428f560002a5c46e186a0a69a38dcaf0e4b1))
* **databricks:** keep a function parameter's comment ([999f5ed](https://github.com/sqlstack-io/sqlquack/commit/999f5edf5c8ad0a9a249b8923b4a967eceefa593))
* **databricks:** keep only raw and adjacent credential values as written ([62fa162](https://github.com/sqlstack-io/sqlquack/commit/62fa162e8fb526bc9720e9065d1871c1c7069a19))
* **databricks:** keep raw and adjacent credential values and raw typed literals ([9d4a165](https://github.com/sqlstack-io/sqlquack/commit/9d4a1650267cf55113a9af596ae15140ac6c9c20))
* **databricks:** keep raw and adjacent spellings in plain-text string fields ([b05cd31](https://github.com/sqlstack-io/sqlquack/commit/b05cd31d40cbfadcb57fd32f830012685703fde8))
* **lint:** resolve a named window written after a parenthesized query ([20f2974](https://github.com/sqlstack-io/sqlquack/commit/20f297429a38f3c6de85195bc429f679fef8d319))
* **semantics:** check only the named windows an OVER reads ([6e472d2](https://github.com/sqlstack-io/sqlquack/commit/6e472d23657a5939ae51cb3bc7dfebc8dbbe3390))
* **semantics:** check the keys of a named window as column references ([ffbf6f8](https://github.com/sqlstack-io/sqlquack/commit/ffbf6f8db2fba15cacaa7ec32eb2c9a49e78662b))
* **semantics:** match a raw typed literal against its plain form when grouping ([3c700d5](https://github.com/sqlstack-io/sqlquack/commit/3c700d55e4b8a81e621dbd364e2069968982652d))
* **semantics:** match grouping expressions whose strings are spelled differently ([08c3ff8](https://github.com/sqlstack-io/sqlquack/commit/08c3ff804751356b26122780962183fd81f545c9))

## [0.20.0](https://github.com/sqlstack-io/sqlquack/compare/v0.19.0...v0.20.0) (2026-11-18)


### Features

* set the function-call depth limit at every parse entry point, up to 512 ([bf55b2b](https://github.com/sqlstack-io/sqlquack/commit/bf55b2b5268e9a569d1f51f7ed8bfb5f1a10f346))

## [0.19.0](https://github.com/sqlstack-io/sqlquack/compare/v0.18.2...v0.19.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **databricks:** sqlquack-syntax adds the Literal::JoinedString variant; code that matches Literal exhaustively must handle it.

### Bug Fixes

* **databricks:** keep a written SELECT * FROM ( query ) apart from a pipe step's input ([343c48a](https://github.com/sqlstack-io/sqlquack/commit/343c48aba8856511a0e7d43aeb7ea6be790dedff))
* **databricks:** keep an insert's parenthesised query apart from a bare one ([ca4766f](https://github.com/sqlstack-io/sqlquack/commit/ca4766f645a903b2abf754fe931c00dd11d24f99))
* **databricks:** keep raw and adjacent string spellings in trees ([75f899a](https://github.com/sqlstack-io/sqlquack/commit/75f899a236fc392a8704f662907f9b511fd9a30a))
* **databricks:** keep WINDOW after a parenthesized query apart from WINDOW inside it ([be79864](https://github.com/sqlstack-io/sqlquack/commit/be79864e9d7662cf3e1f93ce41eb935816d4d795))
* **databricks:** keep WINDOW after a parenthesized query apart from WINDOW over a star of it ([b5a5cbe](https://github.com/sqlstack-io/sqlquack/commit/b5a5cbe7287b546554ffbd91d741536320a04ef5))
* **databricks:** refuse a TIMESTAMP with both WITHOUT and WITH LOCAL TIME ZONE ([933d416](https://github.com/sqlstack-io/sqlquack/commit/933d416d38ea82297103b9b430f5c558a8b9a4d6))
* **databricks:** type a raw string literal as STRING ([b860d19](https://github.com/sqlstack-io/sqlquack/commit/b860d19a68ca181d45427ed56e1a9d95c9c4044a))
* **semantics:** check a join written in parentheses as a bare join ([c07b62c](https://github.com/sqlstack-io/sqlquack/commit/c07b62c39c4ccd957f5f694cb74c569a0cd28c60))
* **semantics:** check USING beside a parenthesised join against its own sides ([6225fbe](https://github.com/sqlstack-io/sqlquack/commit/6225fbe3cb7acaf90fa457e6b46573da57333f97))

## [0.18.2](https://github.com/sqlstack-io/sqlquack/compare/v0.18.1...v0.18.2) (2026-11-18)


### Bug Fixes

* **snowflake:** refuse a bare ALTER instead of panicking ([57e8722](https://github.com/sqlstack-io/sqlquack/commit/57e8722ab0466062c317d8405e9430e3c4fe25fd))

## [0.18.1](https://github.com/sqlstack-io/sqlquack/compare/v0.18.0...v0.18.1) (2026-11-18)


### Bug Fixes

* **databricks:** keep backquoted names, tag key spellings and credential value types in trees ([3d42bc3](https://github.com/sqlstack-io/sqlquack/commit/3d42bc38bfd6be89564ef3982c44c27888a39463))
* **databricks:** keep every pair of parentheses around a relation or a query ([95cfa5c](https://github.com/sqlstack-io/sqlquack/commit/95cfa5cd3923a614bfeb8e062947ab771a4e1978))
* **lint:** check CTEs of a parenthesized query or CTE body ([dc288d1](https://github.com/sqlstack-io/sqlquack/commit/dc288d1f5fc286d8ff9ddf200818dfa383f7f821))
* **semantics:** resolve clauses after a parenthesized query in its scope ([2744091](https://github.com/sqlstack-io/sqlquack/commit/27440910036908d93e3f7ea585cf3aca4804869b))

## [0.18.0](https://github.com/sqlstack-io/sqlquack/compare/v0.17.0...v0.18.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **syntax:** serialised call trees carry set_quantifier in place of distinct.

### Features

* **coverage:** add the Databricks receipt referee and obligation tooling ([d664bd7](https://github.com/sqlstack-io/sqlquack/commit/d664bd7aee12e7aa8a45ad3bcce6ab052d6ec540))
* **coverage:** catalogue Databricks SQL 2026.45 forms, obligations and cases ([afab7da](https://github.com/sqlstack-io/sqlquack/commit/afab7da213633ffe71b8b3252b3085555293eb71))
* **coverage:** screen approved forms for collapsed spellings and gate on it ([d3edd9d](https://github.com/sqlstack-io/sqlquack/commit/d3edd9da090ebeb811bdbd4bbb2db71a9e0bb517))
* **databricks:** parse documented Databricks SQL into trees that keep what was written ([80e56ab](https://github.com/sqlstack-io/sqlquack/commit/80e56ab50a373f4ecd83d3a109b173414435e380))
* **syntax:** record a call's set quantifier, keeping an explicit ALL ([9863126](https://github.com/sqlstack-io/sqlquack/commit/9863126fbe2c5952970729a489931ee343d7f3a8))


### Bug Fixes

* **convert:** count rows for COUNT(*) under any quantifier but DISTINCT ([5377ca7](https://github.com/sqlstack-io/sqlquack/commit/5377ca74c7ddf7116a0934d972d42e158b428624))
* **databricks:** keep the formatter and lint refusing forms whose trees are not reviewed ([fb82b0a](https://github.com/sqlstack-io/sqlquack/commit/fb82b0a4402255a6e35b1607de9081e05c61089c))
* **website:** show the current Snowflake syntax figure and fail CI when it drifts ([28dab7b](https://github.com/sqlstack-io/sqlquack/commit/28dab7bd05df7b2bb08c6c01ba672f5e8be87742))

## [0.17.0](https://github.com/sqlstack-io/sqlquack/compare/v0.16.1...v0.17.0) (2026-11-16)


### Features

* **syntax:** keep the FROM in Snowflake's DATE_PART ( part FROM value ) ([5df8007](https://github.com/sqlstack-io/sqlquack/commit/5df80079bfbba305eefe332f2df70b1a5c4929db))
* **syntax:** type Snowflake's TABLE ( ... ) arguments of data metric functions ([b31c298](https://github.com/sqlstack-io/sqlquack/commit/b31c298397c7ad61411d52a823bd092ebc2df084))


### Bug Fixes

* **snowflake:** keep a stage's PATTERN and DIRECTORY's stage as written ([776ddfd](https://github.com/sqlstack-io/sqlquack/commit/776ddfd8c9dfc2c2987b6be5b40431ef6bcab91c))
* **snowflake:** keep an external table column's NOT NULL and quoted stage ([a3821b0](https://github.com/sqlstack-io/sqlquack/commit/a3821b08b4744cc5e8b9dd777d3903f46f2f9797))
* **snowflake:** keep AT, BEFORE and CHANGES after a FROM call ([f250959](https://github.com/sqlstack-io/sqlquack/commit/f2509597338d3608e08240d76ca5fcc4a34bd181))
* **snowflake:** keep BY and = in ALTER SEQUENCE INCREMENT ([203c8dd](https://github.com/sqlstack-io/sqlquack/commit/203c8dd62a8e3fa5c0c6f40e2ba601fc506f67e6))
* **snowflake:** keep FORCE, ADD, WITH and OR REPLACE in table and index DDL ([f789c72](https://github.com/sqlstack-io/sqlquack/commit/f789c7248a93ecedbd975b4ed0e2f00c03d2a077))
* **snowflake:** keep NOT ENFORCED after a foreign key's reference ([0fec4c1](https://github.com/sqlstack-io/sqlquack/commit/0fec4c1d1119cdb3d5402effa0e2123edfba62f1))
* **snowflake:** keep the IDENTITY, START and GENERATED ALWAYS spellings of columns ([b62c6f3](https://github.com/sqlstack-io/sqlquack/commit/b62c6f3891aa9c1c154b8fafe6159ef11a1c552d))
* **snowflake:** keep the optional WITH before view policies and tags ([6b38506](https://github.com/sqlstack-io/sqlquack/commit/6b385067d51203dcb82e7d7394c63efd6ae194a9))
* **snowflake:** label an online feature table's PRIMARY KEY ([286d50c](https://github.com/sqlstack-io/sqlquack/commit/286d50cbde003f0084ad472a091f647a86743c9e))
* **snowflake:** read // straight after a stage as its path ([20f07ed](https://github.com/sqlstack-io/sqlquack/commit/20f07ed8e5186a13b8af2799ca00bf8dfd0e171b))
* **snowflake:** read a model's quoted stage source as a stage reference ([1b1edf9](https://github.com/sqlstack-io/sqlquack/commit/1b1edf9dc66749dcfa5796c8515123e02ab77710))
* **snowflake:** read event routing regions as strings and SHOW OPENFLOW DATA PLANE INTEGRATIONS LIKE ([0d76ab1](https://github.com/sqlstack-io/sqlquack/commit/0d76ab1e47e8c7406fba9d47767f4da3799b7ae6))
* **snowflake:** refuse a window name inside a semantic view metric window ([b364ec6](https://github.com/sqlstack-io/sqlquack/commit/b364ec6311c55a58ea812aedd49914a9413c3265))
* **snowflake:** refuse UNSET values, a nameless SHOW PARAMETERS IN TABLE, MODIFY CONSTRAINT columns and a bare UNIQUE ([83275ca](https://github.com/sqlstack-io/sqlquack/commit/83275ca61f3af329cd20d3cadeabbca3db52e629))
* **snowflake:** tell LAST and LATEST deployments and IMPORTS aliases apart ([8d69193](https://github.com/sqlstack-io/sqlquack/commit/8d691932d6ccd341fcabc143d895d5111266495a))
* **snowflake:** type a view's RECURSIVE and scope and a materialization's REFRESH_MODE ([ff178bc](https://github.com/sqlstack-io/sqlquack/commit/ff178bc62a1a117ea29a7d5d85f2d337b8ef5d85))
* **snowflake:** type ENABLE, DISABLE and VALIDATE constraint modifiers and keep inline ones ([dde64db](https://github.com/sqlstack-io/sqlquack/commit/dde64db6cbb753badb87e508a635ef063d1ac92b))
* **snowflake:** type SHOW SERVICES EXCLUDE JOBS and OF TYPE ([b88a9a2](https://github.com/sqlstack-io/sqlquack/commit/b88a9a20d8a82767a6005eb1a53ed8bbbbf0f536))
* **snowflake:** type the out-of-line constraints of DEFINE, ICEBERG and DYNAMIC tables ([fd26983](https://github.com/sqlstack-io/sqlquack/commit/fd26983a78e1bea2fe78b55f2a43b0ac10551ff1))
* **syntax-cases:** continue a list whose first item is optional ([a502766](https://github.com/sqlstack-io/sqlquack/commit/a502766274a36f969f647a691eef6f79cbf259f5))
* **syntax-receipts:** classify four errno 1003 post-parse messages as semantic errors ([303d389](https://github.com/sqlstack-io/sqlquack/commit/303d38950be1f2c469c22286da37c458273d8f47))
* **tokenizer:** end a stage at punctuation so a following // is still a comment ([fdb054a](https://github.com/sqlstack-io/sqlquack/commit/fdb054a61fd111a427f5f051f25338efe4fb0d24))

## [0.16.1](https://github.com/sqlstack-io/sqlquack/compare/v0.16.0...v0.16.1) (2026-11-15)


### Bug Fixes

* **ci:** pin DuckShop's SQLBuild to the published 0.231.0 ([d70daf2](https://github.com/sqlstack-io/sqlquack/commit/d70daf21f07163053f16322c78fe2f4388aab032))
* **format:** indent a call's arguments under a line comment before the first one ([30471a5](https://github.com/sqlstack-io/sqlquack/commit/30471a5e93ceb9a6d9fc2773719d29e4be579a53))
* **format:** keep a call's argument indent after a comment between arguments ([60450f9](https://github.com/sqlstack-io/sqlquack/commit/60450f92a8501d599a1c784cc809948b6b2387c4))
* **receipts:** classify 3 more reviewed post-parse Snowflake errnos as semantic ([b143f0e](https://github.com/sqlstack-io/sqlquack/commit/b143f0e8daca2221c995a1675145cccdbdbbb141))
* **snowflake:** give a dynamic table's secondary roles their own property ([e7d8135](https://github.com/sqlstack-io/sqlquack/commit/e7d813577b366f8e4754549888a23be2f3a89c5f))
* **snowflake:** keep a procedure's RETURNS TABLE columns as fields with their quoting ([b93ecd9](https://github.com/sqlstack-io/sqlquack/commit/b93ecd97028f011b783c980ade80476951fec722))
* **snowflake:** keep a table's policy, tag and column actions structured ([729ec8a](https://github.com/sqlstack-io/sqlquack/commit/729ec8ace02a3dd2d8ff46b3af553fa499cdef70))
* **snowflake:** keep an anonymous procedure's options as properties ([6f6611f](https://github.com/sqlstack-io/sqlquack/commit/6f6611f14b531ed92dc6c7a57b1d33ca75686b35))
* **snowflake:** read a MODIFY ( ... ) column list as typed column actions ([f380256](https://github.com/sqlstack-io/sqlquack/commit/f38025693036d78c834662839a629f7ad4476619))
* **snowflake:** refuse nameless ALTER SET and UNSET that Snowflake refuses ([737c81d](https://github.com/sqlstack-io/sqlquack/commit/737c81d3f50395b2f5676cdd552d02482f307869))
* **snowflake:** set a constraint's options on their typed fields ([6d8844c](https://github.com/sqlstack-io/sqlquack/commit/6d8844c1f22b54fb8a7f32e1e77d36ed08e48eee))
* **syntax-cases:** write a Snowflake keyword with a lower-case part instead of filling it ([16441f7](https://github.com/sqlstack-io/sqlquack/commit/16441f7c7ce908e6d852100e1a2b007181d6cc3d))
* **syntax-cases:** write an option of a branch that is one group of options ([22beb13](https://github.com/sqlstack-io/sqlquack/commit/22beb130f456490a3664b779b6bcdd9ee8d4b8c4))

## [0.16.0](https://github.com/sqlstack-io/sqlquack/compare/v0.15.2...v0.16.0) (2026-11-15)


### Features

* **syntax-cases:** give each option its own case when Snowflake refuses the case with every option ([dd29423](https://github.com/sqlstack-io/sqlquack/commit/dd2942359da58df2bdc91ebe89e5e0edcd0a4bd5))
* **syntax-cases:** settle a documented observe case from its agreeing receipts ([59523a0](https://github.com/sqlstack-io/sqlquack/commit/59523a034898c4d98c414893b9728650cb7b8313))
* **syntax-coverage:** accept receipts whose echoed locations were redacted, counted in locations_redacted ([0af6b9e](https://github.com/sqlstack-io/sqlquack/commit/0af6b9eb0ce6a6181ef9b87f34114fe6bccbc62e))


### Bug Fixes

* **receipts:** classify 11 more reviewed post-parse Snowflake errnos as semantic ([7a79c7e](https://github.com/sqlstack-io/sqlquack/commit/7a79c7ec51e1cb9340bd8c292fdf423db43e1e1e))
* **receipts:** classify 20 reviewed post-parse Snowflake errnos as semantic ([95bbd31](https://github.com/sqlstack-io/sqlquack/commit/95bbd31c5bffc13fa181c9353fc1f5f379370190))
* **snowflake:** accept UNSET COMMENT when modifying an external consumer's token ([e1b7851](https://github.com/sqlstack-io/sqlquack/commit/e1b78511e822c96651ee9de4a1712cad7c727854))
* **snowflake:** file a cortex search service's query under AS ([3c78fb2](https://github.com/sqlstack-io/sqlquack/commit/3c78fb201cb5d015a47c0c473c5995ac7814d22a))
* **snowflake:** keep a CREATE SNOWFLAKE class privilege's class path as a name ([fcb06a7](https://github.com/sqlstack-io/sqlquack/commit/fcb06a743d8048707d67a9de6598cfd43475b21c))
* **snowflake:** keep a routine's COPY = ( GRANTS ) as a keyword ([deeefb7](https://github.com/sqlstack-io/sqlquack/commit/deeefb7325827777c7d1d2d96bdb68cc14da87fb))
* **snowflake:** keep a storage location's option keys as keys ([9d597e4](https://github.com/sqlstack-io/sqlquack/commit/9d597e4c33f31d865d31b42431821ed6e9fb140f))
* **snowflake:** keep AS on a RESAMPLE metadata column alias ([62b46a3](https://github.com/sqlstack-io/sqlquack/commit/62b46a3bee11327e55cd383d71abadc6c0b7834b))
* **snowflake:** keep COLUMN and SET/DATA/TYPE words on an altered column ([18da974](https://github.com/sqlstack-io/sqlquack/commit/18da974850a342445ffc82aaf4237a57e2f6d68a))
* **snowflake:** keep how a temporary function was spelled ([06bc929](https://github.com/sqlstack-io/sqlquack/commit/06bc92934efec30501d9deb361fe36d882a9b5c5))
* **snowflake:** keep how a temporary procedure spells TEMP ([b76b514](https://github.com/sqlstack-io/sqlquack/commit/b76b51476f30437dae61e2464faddc08ceb823a9))
* **snowflake:** keep the account of a DCM database definition ([8a8918a](https://github.com/sqlstack-io/sqlquack/commit/8a8918addfa011101d8fc886ceeb4f0ea6581ce2))
* **snowflake:** key an ALTER option list's pairs by name ([3d4866a](https://github.com/sqlstack-io/sqlquack/commit/3d4866acfc795ca71ab20e074fa5b868c6e35dd1))
* **snowflake:** parse an unquoted s3:// URL in ALTER STAGE SET URL ([674b0ab](https://github.com/sqlstack-io/sqlquack/commit/674b0ab6aecd7b8edc97c86121de55b251f72442))
* **snowflake:** read a group's object types as keywords ([eec8538](https://github.com/sqlstack-io/sqlquack/commit/eec853887b9c1c5d7fe888c2da4317c0e25c45cc))
* **snowflake:** read a MATCH_RECOGNIZE pattern as a tree of variables, anchors, groups and quantifiers ([c46fa19](https://github.com/sqlstack-io/sqlquack/commit/c46fa19d21ee825d43ad092e3c02ee6c4da5f48f))
* **snowflake:** read documented property keywords as keywords ([bdaca33](https://github.com/sqlstack-io/sqlquack/commit/bdaca33d3f9fe183249a957bb379665ea36e42f0))
* **snowflake:** refuse EXECUTE AS USER after another property in ALTER TASK SET ([0e51c5b](https://github.com/sqlstack-io/sqlquack/commit/0e51c5be0a789db9d078e514d0edf85546305615))

## [0.15.2](https://github.com/sqlstack-io/sqlquack/compare/v0.15.1...v0.15.2) (2026-11-15)


### Bug Fixes

* **snowflake:** accept a replica source that leaves out its account ([e2627ac](https://github.com/sqlstack-io/sqlquack/commit/e2627acac8b3ad1da42c8e0d6b2fa10ecdda1575))
* **snowflake:** accept SET and UNSET on a named organization ([f4eb433](https://github.com/sqlstack-io/sqlquack/commit/f4eb4332a82cb636505edd8b1eebff8aa451e6a6))
* **snowflake:** accept UNDROP VOLUME ([19bd250](https://github.com/sqlstack-io/sqlquack/commit/19bd2501a875e08db8c116300f813ec00ba73d0b))
* **snowflake:** keep a compute pool's STOP ALL OF TYPE as a property ([6ee2777](https://github.com/sqlstack-io/sqlquack/commit/6ee277729dc84618b95be3efeb22f9f9511463dd))
* **snowflake:** keep a data metric function's left-out column ([d423774](https://github.com/sqlstack-io/sqlquack/commit/d423774656172a0c1774615114ec394a47cbd377))
* **snowflake:** keep a data movement rule's row-limit return type ([71f3d27](https://github.com/sqlstack-io/sqlquack/commit/71f3d27ff6c76cdb5bfeb3242544e00a7edb37b2))
* **snowflake:** keep a sequence's OR ALTER and optional words ([5303167](https://github.com/sqlstack-io/sqlquack/commit/53031674f2c4e176ffafef94d836904e57f7efa5))
* **snowflake:** keep an account policy's FOR ALL scope as a property ([e2d0cc9](https://github.com/sqlstack-io/sqlquack/commit/e2d0cc9478ccd62ef7ee24e365d016ee6199cd24))
* **snowflake:** keep an ALTER action's own IF [ NOT ] EXISTS as a flag ([025de45](https://github.com/sqlstack-io/sqlquack/commit/025de45c3f8bf62c428e545610b27fbb0d92efec))
* **snowflake:** keep an application upgrade's PATCH as a property ([01cac50](https://github.com/sqlstack-io/sqlquack/commit/01cac504ae9c14a38a20c119a2bcce654bfebaff))
* **snowflake:** keep FROM in model and specification create sources ([578fbc5](https://github.com/sqlstack-io/sqlquack/commit/578fbc5e4cc8b870f3486bad3490d07cb64eff6a))
* **snowflake:** keep how a temporary table was spelled ([eeee673](https://github.com/sqlstack-io/sqlquack/commit/eeee67311d1097333efa3872a773fd260003c481))
* **snowflake:** keep KEY = value pairs in ALTER lists keyed ([e9270c3](https://github.com/sqlstack-io/sqlquack/commit/e9270c387626224e754b5ca880aaa104630d3c39))
* **snowflake:** keep PAT as written in token actions ([527eb2f](https://github.com/sqlstack-io/sqlquack/commit/527eb2f2f19a6bc90163daa52808ecd2192aee4e))
* **snowflake:** keep quoting and AS in MATCH_RECOGNIZE names ([51b2bf4](https://github.com/sqlstack-io/sqlquack/commit/51b2bf4acce2b49c974ba62367f69e78f9e9d952))
* **snowflake:** keep whether RUNTIME_VERSION and PACKAGES were written as strings ([5b3b325](https://github.com/sqlstack-io/sqlquack/commit/5b3b325093db181782a4e622eb357177d93858ab))
* **snowflake:** label an Openflow connector's runtime and a runtime's deployment ([1fe132d](https://github.com/sqlstack-io/sqlquack/commit/1fe132daca1121ea2e92e7281665b9fa5ca26074))
* **snowflake:** read a multi-word property value as a keyword phrase ([1a0c294](https://github.com/sqlstack-io/sqlquack/commit/1a0c29463657b80c105c48ab09136078b1b4f44e))
* **snowflake:** read CREATE ORGANIZATION &lt;name&gt; as an organization with properties ([bbf26e5](https://github.com/sqlstack-io/sqlquack/commit/bbf26e514850ed39c23b73c99db5ff6a93a54d41))
* **snowflake:** refuse FORCE before an account policy's FOR ALL scope ([cff2aea](https://github.com/sqlstack-io/sqlquack/commit/cff2aea89505cf3050b038d6b7528d760e4f68a5))

## [0.15.1](https://github.com/sqlstack-io/sqlquack/compare/v0.15.0...v0.15.1) (2026-11-15)


### Bug Fixes

* **syntax:** accept function calls nested up to 256 deep ([a236172](https://github.com/sqlstack-io/sqlquack/commit/a2361727aaabb67c3007755c9999925dfe357b96))
* **syntax:** leave out a create's source when the statement names none ([847e266](https://github.com/sqlstack-io/sqlquack/commit/847e2660f365d40a4430942acf598066b491cb91))

## [0.15.0](https://github.com/sqlstack-io/sqlquack/compare/v0.14.0...v0.15.0) (2026-11-15)


### Features

* **syntax-coverage:** audit forms without obligations and settle generated cases by their receipts ([5df886e](https://github.com/sqlstack-io/sqlquack/commit/5df886e054902c1f1d86fe1ae247803b36b2f250))
* **syntax-coverage:** count a refusal after parsing from a statement run without privileges ([b7f1fad](https://github.com/sqlstack-io/sqlquack/commit/b7f1fad788c0fe20c008f066a9ffec2b0750b906))
* **syntax-coverage:** count Snowflake's syntax error from a statement run without privileges ([7a09b73](https://github.com/sqlstack-io/sqlquack/commit/7a09b736fb768df4c5e945782b6b47567f13a152))
* **syntax:** record Snowflake statements as structured trees that keep what was written ([d758b8c](https://github.com/sqlstack-io/sqlquack/commit/d758b8c76e941f133486e5edc7d998ae734d81f5))


### Bug Fixes

* **snowflake:** accept an online feature table without a warehouse ([71b1b61](https://github.com/sqlstack-io/sqlquack/commit/71b1b61f5cbefe278450ea22d0323c03ea4d48d1))
* **snowflake:** accept one string as a share's SET ACCOUNTS ([8444210](https://github.com/sqlstack-io/sqlquack/commit/8444210cac95cad9f4f35aa3f5e21b7af23bee2f))
* **snowflake:** read CREATE OPENFLOW CONNECTOR, DEPLOYMENT and RUNTIME as trees ([af5807f](https://github.com/sqlstack-io/sqlquack/commit/af5807f612dd643316f33235b5614bf084aefca8))
* **snowflake:** read DROP ACCOUNT with its grace period and DROP MANAGED ACCOUNT ([77c95de](https://github.com/sqlstack-io/sqlquack/commit/77c95de58b87c682accad5d8f9f10f8b7d5bc45a))
* **snowflake:** refuse a bare word where Snowflake takes only a string ([d2087cd](https://github.com/sqlstack-io/sqlquack/commit/d2087cd8491d989fefe414028adbf9a7e8713b9a))
* **snowflake:** refuse a trailing comma in more lists Snowflake rejects ([4b917b0](https://github.com/sqlstack-io/sqlquack/commit/4b917b0d78b7b2b6b380810f4b04e1cf0e0ff5dc))
* **snowflake:** refuse OR REPLACE with IF NOT EXISTS on warehouses ([a1a8273](https://github.com/sqlstack-io/sqlquack/commit/a1a82732167ecf64b3d4c4c02a980e6d787888c5))
* **snowflake:** refuse tags on CREATE OR ALTER SECRET and DEFINE SECRET ([e717f7c](https://github.com/sqlstack-io/sqlquack/commit/e717f7ca15554bff443638f0b55404337cb157e7))
* **snowflake:** reject a bare word in UNDROP IDENTIFIER( ) and stop emitting empty names ([e267ab5](https://github.com/sqlstack-io/sqlquack/commit/e267ab52dff92297c19869a4d607a1568cd0e2e2))
* **syntax-cases:** settle observed cases from probe-role receipts under any setup ([42222de](https://github.com/sqlstack-io/sqlquack/commit/42222de5a32b906e0f341a9e4325b4cab7711436))
* **syntax-catalogue:** type the committed catalogue file as tables of rows ([b6aa931](https://github.com/sqlstack-io/sqlquack/commit/b6aa9319441b1e3ba479ae4b118f52408a6adacc))
* **syntax-receipts:** read errno 90105, no current database, as a post-parse semantic error ([36ad01f](https://github.com/sqlstack-io/sqlquack/commit/36ad01f412f4684eccbf5c6134f8be2b0215fa75))

## [0.14.0](https://github.com/sqlstack-io/sqlquack/compare/v0.13.0...v0.14.0) (2026-11-14)


### Features

* **syntax-coverage:** give each repeated Snowflake list item its own missing, class and wrong-kind obligations ([c1bc963](https://github.com/sqlstack-io/sqlquack/commit/c1bc9637a4e3ea28e88b0390105d57c34b81be90))


### Bug Fixes

* **snowflake:** accept an extra semicolon after a block member ([6ab4b43](https://github.com/sqlstack-io/sqlquack/commit/6ab4b439fae9ad7b752482169e3f4b5ea4f5126c))
* **snowflake:** read a DEFINE TABLE reference without FOREIGN KEY ([4716d40](https://github.com/sqlstack-io/sqlquack/commit/4716d4079db4b7e1388abc643e44f9f48dae66bb))
* **snowflake:** refuse a COPY query column that starts with a dot ([019bcb7](https://github.com/sqlstack-io/sqlquack/commit/019bcb7896787c6030f0883edfee22aad8735a3b))
* **snowflake:** refuse a string after a comma in a group's name list ([de82372](https://github.com/sqlstack-io/sqlquack/commit/de823729a0eb6dcdb7580094628864402297d17a))
* **snowflake:** refuse a trailing comma in lists Snowflake rejects ([29076cb](https://github.com/sqlstack-io/sqlquack/commit/29076cb73186d3f32a229167c83e5f09b6787041))
* **snowflake:** refuse DEFAULT on an untyped column ([58306ca](https://github.com/sqlstack-io/sqlquack/commit/58306cac42788f426d47c2143d71cb8d74308884))
* **snowflake:** report ALTER WAREHOUSE parse errors instead of raw text ([1f5a47d](https://github.com/sqlstack-io/sqlquack/commit/1f5a47d15d75a85d7a243349b54ea729f3a00d7f))
* **snowflake:** require a string key after a comma in header and secret maps ([b51361d](https://github.com/sqlstack-io/sqlquack/commit/b51361d495baec78b9bbdd6a4182fe076d4e7da3))
* **statements:** keep the empty part when keying a call that leaves out its schema ([9688f25](https://github.com/sqlstack-io/sqlquack/commit/9688f2589baee26277aff4aac095d37411e5963f))
* **syntax-coverage:** fill the second list item after an optional first item, and drop the parenthesis of an elided group ([76df2b1](https://github.com/sqlstack-io/sqlquack/commit/76df2b1d4a72453319f58454b7769d6233db8af7))
* **syntax-coverage:** keep a documented Snowflake refusal when a positive renders the same SQL ([d839796](https://github.com/sqlstack-io/sqlquack/commit/d83979689f92a765b5db073d4d9c31938868d0c3))
* **syntax-snowflake:** parse a call that leaves out its schema as a qualified call ([478d767](https://github.com/sqlstack-io/sqlquack/commit/478d767fba452605295fe85ac09f4e0eab487b7e))
* **syntax-snowflake:** represent the part a..b leaves out as null with a flag on its owner ([9801e12](https://github.com/sqlstack-io/sqlquack/commit/9801e127e6c41f85a70cf39002c146261eb03d1f))

## [0.13.0](https://github.com/sqlstack-io/sqlquack/compare/v0.12.1...v0.13.0) (2026-11-14)


### Features

* **snowflake:** keep routine and task properties, WITH, FORCE, quoted UNSET names, contact purposes and grant targets as tree fields ([cc0d126](https://github.com/sqlstack-io/sqlquack/commit/cc0d1265c62bb7ab0109eac385a0da9800b9bdc2))
* **snowflake:** parse CREATE TASK, CREATE VARIABLE, CREATE TAG, CONNECTION, DCM PROJECT and ALTER WAREHOUSE into typed trees ([cc0d126](https://github.com/sqlstack-io/sqlquack/commit/cc0d1265c62bb7ab0109eac385a0da9800b9bdc2))
* **syntax-coverage:** classify Snowflake name, word, numeric and placeholder operands, each with a wrong-kind case ([cc0d126](https://github.com/sqlstack-io/sqlquack/commit/cc0d1265c62bb7ab0109eac385a0da9800b9bdc2))
* **syntax-coverage:** re-baseline Snowflake form coverage to 2,826 verified of 3,479 forms (from 2,730) ([cc0d126](https://github.com/sqlstack-io/sqlquack/commit/cc0d1265c62bb7ab0109eac385a0da9800b9bdc2))


### Bug Fixes

* **snowflake:** match recorded verdicts for typed operands ([63f2195](https://github.com/sqlstack-io/sqlquack/commit/63f21954e1b147a57edb92081819c4797b9fa558))
* **snowflake:** record no name for an unnamed ALTER USER or ON ACCOUNT grant, and flag an access token's own IF [NOT] EXISTS ([cc0d126](https://github.com/sqlstack-io/sqlquack/commit/cc0d1265c62bb7ab0109eac385a0da9800b9bdc2))
* **snowflake:** refuse reserved words as INSERT, MERGE, LIKE, SET and UNSET names ([cc0d126](https://github.com/sqlstack-io/sqlquack/commit/cc0d1265c62bb7ab0109eac385a0da9800b9bdc2))

## [0.12.1](https://github.com/sqlstack-io/sqlquack/compare/v0.12.0...v0.12.1) (2026-11-13)


### Bug Fixes

* **syntax-coverage:** give numeric Snowflake operands a wrong-kind case ([4c8dfa6](https://github.com/sqlstack-io/sqlquack/commit/4c8dfa65d803151df0a0e87274017284135d8d33))
* **syntax:** keep a SHOW DELEGATED AUTHORIZATIONS clause as its scope ([fb725bf](https://github.com/sqlstack-io/sqlquack/commit/fb725bfdc7a2f63da1359ad624970d3a3316b55b))
* **syntax:** match recorded Snowflake verdicts and keep SHOW, task and routine modifiers in the tree ([d4ca770](https://github.com/sqlstack-io/sqlquack/commit/d4ca77041337a9f30f5a15827684a8f4ac4aefb7))
* **syntax:** match recorded Snowflake verdicts for listing filters, routine maps, Iceberg versions and partial CREATE kinds ([3bd7322](https://github.com/sqlstack-io/sqlquack/commit/3bd73222493fae27e6095de30763a489f8b553bc))
* **syntax:** match recorded Snowflake verdicts for numeric operands given a string ([e8ab1f7](https://github.com/sqlstack-io/sqlquack/commit/e8ab1f7e10cd7bf55dbd6f369b9fe707a86bc990))
* **syntax:** refuse a malformed CREATE INTERACTIVE WAREHOUSE and read MAX_STALENESS as a string ([cfe1e85](https://github.com/sqlstack-io/sqlquack/commit/cfe1e85b00222b956414d07b1a80505cac051126))
* **syntax:** structure a lone Snowflake table contact and read SNAPSHOT POLICY before SET as a snapshot name ([721eb8f](https://github.com/sqlstack-io/sqlquack/commit/721eb8ffb3815cbce7b53a5f7f3620cbddd27b19))

## [0.12.0](https://github.com/sqlstack-io/sqlquack/compare/v0.11.3...v0.12.0) (2026-11-13)


### Features

* **syntax:** parse Snowflake EXECUTE IMMEDIATE into a structured node ([5cfcbe0](https://github.com/sqlstack-io/sqlquack/commit/5cfcbe0f053fb914c41e9c81c99c94bc95c7e581))


### Bug Fixes

* **syntax:** check a CREATE VARIABLE's type, default and comment ([66f09a0](https://github.com/sqlstack-io/sqlquack/commit/66f09a09390ca6dc60c878c3de7292cdbcf25694))
* **syntax:** check DESCRIBE FUNCTION TABLE arguments ([f556c0f](https://github.com/sqlstack-io/sqlquack/commit/f556c0fc4c368bbcb9185fb2f7ef2b1d1c24a99f))
* **syntax:** check warehouse table lists, ABORT, unnamed actions and connector PUSH ([f4ec2d3](https://github.com/sqlstack-io/sqlquack/commit/f4ec2d3ca597cb8ed7edcccc4a30db1d7130ba5f))
* **syntax:** follow the recorded RESULTSET, notebook name and SHOW SERVICES verdicts ([f0799e7](https://github.com/sqlstack-io/sqlquack/commit/f0799e716d8700e5c86c50d4b3e3a75d406d6546))
* **syntax:** read a lone APPLICATION, CLASS or grantee kind in Snowflake SHOW as a name ([1c7b1bf](https://github.com/sqlstack-io/sqlquack/commit/1c7b1bffe6854e7b6361adb1b8cb50bfe4095f0b))
* **syntax:** read a notebook named PROJECT with options and an unnamed ALTER WAREHOUSE IF EXISTS ([908ad5b](https://github.com/sqlstack-io/sqlquack/commit/908ad5b33c5d4f306c3df36503a8c487e5b2a818))
* **syntax:** read SHOW WITH PRIVILEGES as documented privileges ([8565bf4](https://github.com/sqlstack-io/sqlquack/commit/8565bf4c678097cbf698a6c3e7b9616550dfdaee))
* **syntax:** refuse CONTACT on an event table ([de1fa67](https://github.com/sqlstack-io/sqlquack/commit/de1fa67039eec211627d9cc6d3940067c915de89))

## [0.11.3](https://github.com/sqlstack-io/sqlquack/compare/v0.11.2...v0.11.3) (2026-11-13)


### Bug Fixes

* **syntax-receipts:** place errno 921 parse errors as syntax errors ([e770e16](https://github.com/sqlstack-io/sqlquack/commit/e770e16beac6afe81defd78e9399c49c444c8dfe))
* **syntax-receipts:** place errors that show Snowflake read an object statement as semantic ([ecce335](https://github.com/sqlstack-io/sqlquack/commit/ecce335b9df74428d744bc25ea78799e7ad66ef5))
* **syntax:** accept documented EXECUTE IMMEDIATE sources and keep DEFINE in DEFINE text ([4938fa7](https://github.com/sqlstack-io/sqlquack/commit/4938fa7b51f1e13c79f7f6345c4ee329ba28a741))
* **syntax:** check external agents, connector versions, root task lists and organization user groups ([55b02e6](https://github.com/sqlstack-io/sqlquack/commit/55b02e67f20e515d6a31d34dc7b92357236daba5))
* **syntax:** check SHOW SERVICES, service snapshots and DEFINE FILE FORMAT modifiers ([50f569d](https://github.com/sqlstack-io/sqlquack/commit/50f569d8e0bf0042f74ded8033b89f539163d179))
* **syntax:** keep INCREMENT = to Snowflake and read SET INCREMENT as an integer ([f2d1e81](https://github.com/sqlstack-io/sqlquack/commit/f2d1e81880d6c66c18d0d1d997b4910f88ee1c95))
* **syntax:** need a user name to rename, enroll MFA, or set a user policy or tag ([a2386f9](https://github.com/sqlstack-io/sqlquack/commit/a2386f97d6abf18d571e4597e21fe1ec5a3677e9))
* **syntax:** read ALTER DYNAMIC TABLE actions the way Snowflake records them ([6a6e004](https://github.com/sqlstack-io/sqlquack/commit/6a6e004333ebad90e6b94f3879892d7e7781d881))
* **syntax:** read ALTER SEQUENCE SET and the smallest sequence START ([5516f15](https://github.com/sqlstack-io/sqlquack/commit/5516f15c124b08cf9301aaed0ab6b3c5b0bb17da))
* **syntax:** read CREATE and ALTER POSTGRES INSTANCE as Snowflake does ([94cc0c8](https://github.com/sqlstack-io/sqlquack/commit/94cc0c8f59868dc3d8ab2850e2046c1725335694))
* **syntax:** read dynamic table clones, SET and event routing rules as the probe batch recorded ([5e87a78](https://github.com/sqlstack-io/sqlquack/commit/5e87a78bb61cb5d0e7d1e972b00a5c074e8b7707))
* **syntax:** read external consumers, AI functions, EXECUTE IMMEDIATE and DEFINE of tags, pipes and code bundles as Snowflake does ([81d9549](https://github.com/sqlstack-io/sqlquack/commit/81d954981779ad4567309fb7a0c62407d4121a86))
* **syntax:** read notebook projects, organization profiles and group name properties as Snowflake does ([6559625](https://github.com/sqlstack-io/sqlquack/commit/65596259af720e99f3531535b94346cd07c87074))
* **syntax:** read Snowflake GRANT, REVOKE and SHOW GRANTS as Snowflake does ([9e31fde](https://github.com/sqlstack-io/sqlquack/commit/9e31fde5144880b820abb7f2ed8dcbcbb9d708ef))
* **syntax:** read the object statement shapes the probe batch settled ([7d2a329](https://github.com/sqlstack-io/sqlquack/commit/7d2a329a10b0357c690068a57e61867a78b34f1f))

## [0.11.2](https://github.com/sqlstack-io/sqlquack/compare/v0.11.1...v0.11.2) (2026-11-13)


### Bug Fixes

* **syntax:** accept DEFINE DATABASE and SCHEMA with properties ([f8193fd](https://github.com/sqlstack-io/sqlquack/commit/f8193fd548594162300c580d23374ad4a96a14d0))
* **syntax:** read CREATE and ALTER DATA MOVEMENT RULE as Snowflake does ([71aaa30](https://github.com/sqlstack-io/sqlquack/commit/71aaa3075142e03a910bb16d3dcbe2daaa2c608c))
* **syntax:** read CREATE and DEFINE ALERT as Snowflake does ([16d0f5e](https://github.com/sqlstack-io/sqlquack/commit/16d0f5e694478d7e8e63357112fcb75b71a7d353))
* **syntax:** read CREATE and DEFINE STREAMLIT as Snowflake does ([02610d6](https://github.com/sqlstack-io/sqlquack/commit/02610d6756ecc608cbe6aacfa9b0a4524148b4c3))
* **syntax:** read CREATE BACKUP SET, SNAPSHOT SET and APPLICATION as Snowflake does ([3457610](https://github.com/sqlstack-io/sqlquack/commit/34576100b797b61a30bd6f78178625e1cb2ab650))
* **syntax:** read CREATE CORTEX SEARCH SERVICE as Snowflake does ([9f5f666](https://github.com/sqlstack-io/sqlquack/commit/9f5f666e5bcda9d1908b9f6f1e11e58e86149b9e))
* **syntax:** read CREATE EXTERNAL and ORGANIZATION LISTING as Snowflake does ([cf25d86](https://github.com/sqlstack-io/sqlquack/commit/cf25d864c2f1575e6d1449478a245707d4139515))
* **syntax:** read CREATE SERVICE and APPLICATION SERVICE as Snowflake does ([d8725e4](https://github.com/sqlstack-io/sqlquack/commit/d8725e40f090d9c508921671b8d136f615ac5069))
* **syntax:** read Snowflake procedure modes, handler words and scoped tables ([e4b5543](https://github.com/sqlstack-io/sqlquack/commit/e4b55437511e463d5c0eb636386913c373e1ac77))

## [0.11.1](https://github.com/sqlstack-io/sqlquack/compare/v0.11.0...v0.11.1) (2026-11-13)


### Bug Fixes

* **lint:** read a FIRST or LAST join alias as the relation's alias ([f009b82](https://github.com/sqlstack-io/sqlquack/commit/f009b828ab1ad8209186bd8ec5da8f0d6ec84b7e))
* **syntax:** accept an online feature table without TARGET_LAG or with IF NOT EXISTS ([98e46f8](https://github.com/sqlstack-io/sqlquack/commit/98e46f86dba50ceecaac286ef829e02f9ae1db62))
* **syntax:** read ALTER and DROP MODEL monitor as a model named or qualified by monitor ([8fe9485](https://github.com/sqlstack-io/sqlquack/commit/8fe9485dcd1dd0a4c10c3f0ca23dd10e87af4a46))
* **syntax:** record a SEMANTIC_VIEW that writes DIMENSIONS before METRICS or FACTS ([8343a82](https://github.com/sqlstack-io/sqlquack/commit/8343a82f5dd324084270562f92a47ed39d77a35d))
* **syntax:** record a stage path as a stage reference, not a string ([75399f2](https://github.com/sqlstack-io/sqlquack/commit/75399f21ce7e53f85e785b23f11864f7ab3969b1))

## [0.11.0](https://github.com/sqlstack-io/sqlquack/compare/v0.10.0...v0.11.0) (2026-11-12)


### Features

* **syntax:** give nine Snowflake property-list CREATE kinds structured trees ([351d2c2](https://github.com/sqlstack-io/sqlquack/commit/351d2c2dee619fb333cb45852bb2f887123725d4))


### Bug Fixes

* **syntax:** accept a COPY FILES stage written as a string literal ([1e89bad](https://github.com/sqlstack-io/sqlquack/commit/1e89bad985c0baa6d59af9a428a0af9771e67936))
* **syntax:** end compute pool and artifact repository CREATEs at their tag list, and name RSS ([dee1656](https://github.com/sqlstack-io/sqlquack/commit/dee1656a64822c8ef38c91153e00d2b601a2e832))
* **syntax:** keep a parenthesized property list flat ([a8db36d](https://github.com/sqlstack-io/sqlquack/commit/a8db36d0297e1a52cbb77cb54816d879e5b61a32))
* **syntax:** keep FOR APPLICATION to compute pools, read CREATE MODEL monitor as a model, and refuse a job service option given on both sides of FROM ([b2a8bc5](https://github.com/sqlstack-io/sqlquack/commit/b2a8bc5eb289f8eecbb0456b925cc18cede0da5e))
* **syntax:** read a bare FIRST or LAST as a join alias, refuse FIRST ( x ) after an aliased table, and take job service options before FROM ([925f2f7](https://github.com/sqlstack-io/sqlquack/commit/925f2f77185694782d470f05a2d94a03c77d9598))
* **syntax:** record AS on a table alias only when the SQL writes it ([6c2692b](https://github.com/sqlstack-io/sqlquack/commit/6c2692b000423d74ecf61d13895f460da7373593))

## [0.10.0](https://github.com/sqlstack-io/sqlquack/compare/v0.9.0...v0.10.0) (2026-11-12)


### Features

* **syntax:** check the head and option lists of Snowflake statements kept as text ([48f2895](https://github.com/sqlstack-io/sqlquack/commit/48f28959f3557753a065be8dd189eeb730dbd47e))


### Bug Fixes

* **syntax:** name DELETE USING subqueries, semantic views and FIRST/LAST join aliases as what they are ([506cc2e](https://github.com/sqlstack-io/sqlquack/commit/506cc2e7c54c828c2658743fe4e08bd3376b8f41))

## [0.9.0](https://github.com/sqlstack-io/sqlquack/compare/v0.8.0...v0.9.0) (2026-11-12)


### Features

* **syntax:** check Snowflake class instance commands against their grammar ([8ace8c0](https://github.com/sqlstack-io/sqlquack/commit/8ace8c06dbe307d3d912608319f5ba346a92c7c5))
* **syntax:** parse EXECUTE DCM PROJECT plan, deploy and preview ([23aae47](https://github.com/sqlstack-io/sqlquack/commit/23aae474a136ebdb6925c93a89691f4e8e10a201))


### Bug Fixes

* **syntax:** keep DCM names and anonymous procedure return nullability in the tree ([24c23aa](https://github.com/sqlstack-io/sqlquack/commit/24c23aa4a0d13794fa8c924b3f997084ba0886ab))
* **syntax:** refuse a null-input clause on a Snowflake handler-language anonymous procedure ([4e6a694](https://github.com/sqlstack-io/sqlquack/commit/4e6a69440317be5fd501b8af84d593440dff850b))

## [0.8.0](https://github.com/sqlstack-io/sqlquack/compare/v0.7.0...v0.8.0) (2026-11-12)


### Features

* **syntax:** build Snowflake semantic views as nodes ([45d2ebb](https://github.com/sqlstack-io/sqlquack/commit/45d2ebb54a69f9333dbf03fa49ed7c42a44d5937))
* **syntax:** check Snowflake ALTER VIEW properties against their grammar ([ad4c296](https://github.com/sqlstack-io/sqlquack/commit/ad4c296887137827db360364535f4f3823bdaa72))
* **syntax:** check Snowflake streams against their grammar ([2837449](https://github.com/sqlstack-io/sqlquack/commit/2837449b3f2979604a54a20b11ce6d5216cdcade))
* **syntax:** check Snowflake views and materialized views against their grammar ([bd58df1](https://github.com/sqlstack-io/sqlquack/commit/bd58df1d34aabc04fbac7c306479f67a0302ef1a))


### Bug Fixes

* **semantics:** give every select item its range through each dialect's strict parser ([8e7bfdc](https://github.com/sqlstack-io/sqlquack/commit/8e7bfdc157a119feab49b15437e0415710aa966a))
* **syntax:** read a Snowflake view's column list after its properties ([344755e](https://github.com/sqlstack-io/sqlquack/commit/344755e758f52cc5ad8cd3af4a6aa95a0d62b498))
* **syntax:** read every Snowflake stream option on every source ([4bd716c](https://github.com/sqlstack-io/sqlquack/commit/4bd716c195599cad928fe559b0f73754c90e20b4))
* **syntax:** refuse Snowflake view shapes its receipts reject ([6b23d65](https://github.com/sqlstack-io/sqlquack/commit/6b23d6570ff7c8ce273ce3296a15dab83f050096))

## [0.7.0](https://github.com/sqlstack-io/sqlquack/compare/v0.6.0...v0.7.0) (2026-11-12)


### Features

* **convert:** run FULL JOIN USING after a JOIN without ON left to right ([1cbc3bd](https://github.com/sqlstack-io/sqlquack/commit/1cbc3bde743bc1bcb7f9f9daafc5b6e44678d293))


### Bug Fixes

* **syntax-cases:** render external table options and DCM environments as documented ([dc5dd46](https://github.com/sqlstack-io/sqlquack/commit/dc5dd46df2b85854a89c16c27e5a9d1c32188d5a))

## [0.6.0](https://github.com/sqlstack-io/sqlquack/compare/v0.5.1...v0.6.0) (2026-11-12)


### Features

* **convert:** convert TOP and FETCH FIRST to LIMIT ([b593f7e](https://github.com/sqlstack-io/sqlquack/commit/b593f7e12da474961e85cbf24941d6832ca11eaa))
* **convert:** lay out DuckDB output and helper macros with the formatter ([be7425b](https://github.com/sqlstack-io/sqlquack/commit/be7425bf45ea9a23c6b4e51bcf9a6999fe0e1be2))
* **convert:** run JOIN without ON as a cross join and name more unaliased columns ([8f02569](https://github.com/sqlstack-io/sqlquack/commit/8f025691b82e42d83ec395c0c6cfe25c18b5335f))
* **format:** break wide window specifications and keep one-line clauses on their header ([61e7a4e](https://github.com/sqlstack-io/sqlquack/commit/61e7a4e49e9f44f2381579b72adf2a3df4e1f233))
* **format:** give parenthesised groups that span lines their own lines ([c8e14ba](https://github.com/sqlstack-io/sqlquack/commit/c8e14ba9dfc40d6848d3f7fa4566d66b058607ff))
* **format:** keep token case on request and lay out converted DuckDB SQL ([4637fde](https://github.com/sqlstack-io/sqlquack/commit/4637fdeec6f8fb77d8f8323643f816f929a6eecf))
* **semantics:** give each output column its expression's byte range ([f09d2e9](https://github.com/sqlstack-io/sqlquack/commit/f09d2e9027c161771bf744f3f1aee8a5ace4a1cc))
* **syntax:** accept Snowflake's scoped and volatile temporary tables ([8d5ba02](https://github.com/sqlstack-io/sqlquack/commit/8d5ba02a0b57911af27bb41e74eddb9d0e432beb))
* **syntax:** build Snowflake dynamic iceberg and interactive tables as nodes ([ad40a47](https://github.com/sqlstack-io/sqlquack/commit/ad40a47873dda561493ab5f3a0d8c087deea3257))
* **syntax:** build Snowflake table and view governance actions as nodes ([b98b9a0](https://github.com/sqlstack-io/sqlquack/commit/b98b9a0c98617c1b691356aedaea987a88c76e9d))
* **syntax:** build Snowflake tables with policies as structured nodes ([168431e](https://github.com/sqlstack-io/sqlquack/commit/168431e272e673a6397140b6be1d7d4502d65538))
* **syntax:** check Snowflake DCM table definitions against the table grammar ([d88fa2f](https://github.com/sqlstack-io/sqlquack/commit/d88fa2f55e9fdd7efd056b6552225b9b23697dca))
* **syntax:** check Snowflake event, event routing and online feature tables ([2e21de6](https://github.com/sqlstack-io/sqlquack/commit/2e21de6171ce763638cbcda8292061258da4cb89))
* **syntax:** check Snowflake hybrid table indexes ([38ae49e](https://github.com/sqlstack-io/sqlquack/commit/38ae49e3532c5dad7a6e391a524998b4a3be990c))
* **syntax:** check Snowflake iceberg and dynamic tables against their grammar ([498be3a](https://github.com/sqlstack-io/sqlquack/commit/498be3acd47f2fd1361567b88a05176bfa9e9c15))
* **syntax:** check Snowflake table search optimization targets ([5ac49ea](https://github.com/sqlstack-io/sqlquack/commit/5ac49eafc5b99d9882839a3d0911bcadc7756345))
* **syntax:** parse Snowflake external tables into structured nodes ([39207dd](https://github.com/sqlstack-io/sqlquack/commit/39207dd93c0483f0889d27d2d3e44ace200d8797))
* **syntax:** parse Snowflake iceberg column type and write default actions ([b2725c8](https://github.com/sqlstack-io/sqlquack/commit/b2725c8b2e96f6c71ddb078740dd20eabade6edb))
* **syntax:** parse Snowflake iceberg partition evolution ([1872de0](https://github.com/sqlstack-io/sqlquack/commit/1872de03bd426a3881b8f9fe3ca12ff89f306f64))
* **syntax:** parse Snowflake table reclustering and iceberg refresh ([7d42d8b](https://github.com/sqlstack-io/sqlquack/commit/7d42d8b0e88f4406b910db37fae20d0a3346926b))
* **syntax:** parse Snowflake's key and unnamed constraint drops and constraint renames ([066cf8d](https://github.com/sqlstack-io/sqlquack/commit/066cf8d85ee6be57f75c623ed904d82c807895e2))
* **syntax:** read several Snowflake table properties after one SET ([d3523c7](https://github.com/sqlstack-io/sqlquack/commit/d3523c7343bd74429d88f817eb551e30959f3a9d))
* **syntax:** read Snowflake ALTER TABLE ADD with the table grammar ([5939f22](https://github.com/sqlstack-io/sqlquack/commit/5939f22862a04d69a12bfdaa60757b95a39647f1))


### Bug Fixes

* **check:** refuse == as Snowflake does, with a new SQ0206 ([86e200b](https://github.com/sqlstack-io/sqlquack/commit/86e200b05f8769ae352a4c77e970f97c762705f2))
* **diagnostics:** keep node names and guessed aliases out of the unaliased column message ([cd64a37](https://github.com/sqlstack-io/sqlquack/commit/cd64a37109271ac06a842cc426ea190a8b89cced))
* **format:** keep a sign touching a modulo, which DuckDB reads as one operator ([50734ca](https://github.com/sqlstack-io/sqlquack/commit/50734ca952e0864bc16b81492372438312b32557))
* **format:** keep the extra indent of a tighter operator under a looser one ([bab166c](https://github.com/sqlstack-io/sqlquack/commit/bab166c50a5b714bb485f051b500f9a96cec752b))
* **semantics:** leave every set operation's outputs without a range ([23c1099](https://github.com/sqlstack-io/sqlquack/commit/23c10991e3994b0f612f5828664f58b0ddf06580))
* **syntax-coverage:** fail on a not-submitted entry whose case has a receipt ([cde63cd](https://github.com/sqlstack-io/sqlquack/commit/cde63cdf46fbcdaace287b6be8f208649e7c01f5))
* **syntax-receipts:** count a run-database packet's repeated template once ([ee638f5](https://github.com/sqlstack-io/sqlquack/commit/ee638f5a8f02ada8f4634293ffe13879447f764d))
* **syntax-receipts:** document the phase rules in order and keep timeouts refused ([c3a5599](https://github.com/sqlstack-io/sqlquack/commit/c3a5599d6aeb63a0b5dafba320cccb8eca81c9cd))
* **syntax-receipts:** import execute runs that have no run database ([01ace82](https://github.com/sqlstack-io/sqlquack/commit/01ace826bc50e5d04b5ab967cac3d74a106fa59b))
* **syntax-receipts:** place replication not enabled for the account as semantic ([e55255a](https://github.com/sqlstack-io/sqlquack/commit/e55255a01ce4c0b1c700244d33dec7a343cdd6ce))
* **syntax-receipts:** place reviewed errors whose message shows Snowflake parsed the statement ([bcc7178](https://github.com/sqlstack-io/sqlquack/commit/bcc71789d71f4c6a964efe674879ffe3d2b7daec))
* **syntax-receipts:** refuse a record whose connector failed before Snowflake answered ([9b67a8b](https://github.com/sqlstack-io/sqlquack/commit/9b67a8b2b7baf92896fb32fb2b039c5fe4596b19))
* **syntax-receipts:** refuse a run-database packet carrying another run's template ([722d8b8](https://github.com/sqlstack-io/sqlquack/commit/722d8b88862d75b5e43b9c46863b6acdb2479482))
* **syntax:** keep the parentheses of a set operation that starts a longer one ([20078f8](https://github.com/sqlstack-io/sqlquack/commit/20078f89f22f7e9dacb31ecff31b86501b5780b2))
* **syntax:** keep the parse in parse_strict so the instruction guard counts it ([4f5cdfa](https://github.com/sqlstack-io/sqlquack/commit/4f5cdfa75f77b224316daaf88009ce9dbce6b25f))
* **syntax:** keep the source range of Snowflake table column names ([451032f](https://github.com/sqlstack-io/sqlquack/commit/451032f051834263da892d1234b2b625ad47537d))
* **syntax:** name what is missing when a statement ends where an expression belongs ([b802ca9](https://github.com/sqlstack-io/sqlquack/commit/b802ca9c327ce3aebe6ba8d39c54e3d1b0a38009))
* **syntax:** parse keyword lambda parameters and nested parenthesised set operations ([9e2b9b6](https://github.com/sqlstack-io/sqlquack/commit/9e2b9b6ee95541ce7f0da29c31cf7c5ca1b9c996))
* **syntax:** parse Snowflake timestamp conversions with no arguments ([369de78](https://github.com/sqlstack-io/sqlquack/commit/369de78e41bf5757c5b04ecc5f43112f4242583c))
* **syntax:** point a dangling operator before GROUP BY or ORDER BY at the clause ([9d34f79](https://github.com/sqlstack-io/sqlquack/commit/9d34f7988293bfa224463f7cce4e64a666e26188))
* **syntax:** read every secondary role of a Snowflake dynamic table ([b18355d](https://github.com/sqlstack-io/sqlquack/commit/b18355d94d6fb460de7d9424b7ce896726783d08))
* **syntax:** record a star's source range in a located parse ([d91f489](https://github.com/sqlstack-io/sqlquack/commit/d91f4892347fe0eca8e953c913c79a3788308406))
* **syntax:** refuse misplaced Snowflake table actions ([fb4e866](https://github.com/sqlstack-io/sqlquack/commit/fb4e8668aefcf201ab7e836d04cc03c1ff423d9a))
* **syntax:** require a value for every Snowflake session setting ([32ddec1](https://github.com/sqlstack-io/sqlquack/commit/32ddec120cd45fe0b7d8dee9cf9bf2500e2004de))


### Performance Improvements

* **semantics:** map output ranges in ASCII SQL without scanning it ([8a2ea92](https://github.com/sqlstack-io/sqlquack/commit/8a2ea92ee9976d262ea52ee9f815ef3ee9c59e34))

## [0.5.1](https://github.com/sqlstack-io/sqlquack/compare/v0.5.0...v0.5.1) (2026-11-11)


### Bug Fixes

* **lint:** stop panicking on a query that ends in FROM ([4ae2e6a](https://github.com/sqlstack-io/sqlquack/commit/4ae2e6a2b8c21059251be6802f53f7f3cb489b29))
* **semantics:** accept LAG and LEAD with one or two arguments in DuckDB ([6ba17ca](https://github.com/sqlstack-io/sqlquack/commit/6ba17cab252488aa3543e1a9c334d961b5db7624))
* **semantics:** leave a DuckDB TIMESTAMP(p) cast untyped unless p is 6 ([4f7b865](https://github.com/sqlstack-io/sqlquack/commit/4f7b865ef3211ce2e620a06d191f8c844ae34ac2))
* **semantics:** let a derived table inside a LATERAL subquery read enclosing items ([f9bcb57](https://github.com/sqlstack-io/sqlquack/commit/f9bcb5750fa6541344820b52d0dd0ecbdca8ac74))
* **semantics:** let a FROM item read only the items before it, and accept a DuckDB derived table without LATERAL that reads an earlier FROM item as implicitly lateral, as DuckDB runs it ([aad9f8f](https://github.com/sqlstack-io/sqlquack/commit/aad9f8fb5ea6b15b30059f381786fda04f634465))
* **semantics:** stop reading a lambda parameter as an ungrouped column, so lambdas in grouped queries are no longer rejected ([226a3a8](https://github.com/sqlstack-io/sqlquack/commit/226a3a839637b68a3080dd6edf4f756e5a742d5d))
* **semantics:** type DuckDB JSON casts, to_json, AT TIME ZONE and TO_TIMESTAMP ([e509581](https://github.com/sqlstack-io/sqlquack/commit/e509581f562c88a8d6c53830979dce9301fd45fe))

## [0.5.0](https://github.com/sqlstack-io/sqlquack/compare/v0.4.1...v0.5.0) (2026-11-10)


### Features

* **verify:** reuse the judgements of unchanged cases and judge cases in parallel ([3a0068f](https://github.com/sqlstack-io/sqlquack/commit/3a0068f5ea0b90174c7fb6d08b006de3a4057a26))


### Bug Fixes

* **lineage:** give a merged column its strongest branch's transform kind ([0a86a2d](https://github.com/sqlstack-io/sqlquack/commit/0a86a2d4765ecfbf76783ba50110dc807068b467))

## [0.4.1](https://github.com/sqlstack-io/sqlquack/compare/v0.4.0...v0.4.1) (2026-11-10)


### Performance Improvements

* **convert:** divide wide decimals through one helper macro ([3d7ce28](https://github.com/sqlstack-io/sqlquack/commit/3d7ce28f80f9374b550d2f9fcfcd10d7bb8392ad))

## [0.4.0](https://github.com/sqlstack-io/sqlquack/compare/v0.3.0...v0.4.0) (2026-11-10)


### ⚠ BREAKING CHANGES

* **config:** split the user sqlquack.toml from the evidence policy

### Features

* **config:** split the user sqlquack.toml from the evidence policy ([017327d](https://github.com/sqlstack-io/sqlquack/commit/017327d3a465892c1dd03640adaf0492c767ac96))


### Bug Fixes

* **config:** keep refusing a fact under --strict when [allow] refuses it ([6fc9ba1](https://github.com/sqlstack-io/sqlquack/commit/6fc9ba19704f6180e93595af1f73d72fba8b769b))


### Performance Improvements

* **syntax:** cap the token list a tokenize run reserves up front ([f9f37b3](https://github.com/sqlstack-io/sqlquack/commit/f9f37b37acfd6e62f07b2643f214a850772f7389))

## [0.3.0](https://github.com/sqlstack-io/sqlquack/compare/v0.2.0...v0.3.0) (2026-11-10)


### ⚠ BREAKING CHANGES

* **census:** --names is removed. Use --detailed for a named report and --anonymous for a report without names.
* **census:** the previous anonymous counts report moves behind --detailed. --names and --assume-supported now require --detailed, and the slowest-files list appears only in detailed mode. Census now exits 1 when any file is blocked.

### Features

* **census:** add --anonymous for a shareable counts-only report ([f94b4d9](https://github.com/sqlstack-io/sqlquack/commit/f94b4d971f4cf63c731031929a0eaeb4b813670a))
* **census:** name the unknown relation in a name-resolution cause ([c587e72](https://github.com/sqlstack-io/sqlquack/commit/c587e72c464cbeb7403600c4e60253e84c6d2b9c))
* **census:** report a diagnostic for each blocked file ([fbadd64](https://github.com/sqlstack-io/sqlquack/commit/fbadd645020ed10f1cd8d9046447990f4ae37e15))
* **cli:** explain known differences and list them or every code ([9d62bf2](https://github.com/sqlstack-io/sqlquack/commit/9d62bf2224730e18db14b0911b909d96292122d1))
* **cli:** plain-English diagnostics and a one-line summary of known differences ([4758180](https://github.com/sqlstack-io/sqlquack/commit/47581809f3b59a7ee325378765187c6567fe2562))
* **cli:** quote the policy file's reason in --verbose known-difference warnings ([c1ed980](https://github.com/sqlstack-io/sqlquack/commit/c1ed980c27ba78ab8eb5dfcbcf048b9a029d26d8))
* **policy:** describe all 38 known differences in plain English ([101b811](https://github.com/sqlstack-io/sqlquack/commit/101b8111820aace201818c161db1106c250d1f5a))
* **policy:** describe known differences in plain English ([c93f4ee](https://github.com/sqlstack-io/sqlquack/commit/c93f4eec8eaaf98b8912d809ca9312efdfdbbb70))
* **sqlserver:** read FOR SYSTEM_TIME as the table's version, its bounds a constant or a variable as SQL Server requires ([0b68995](https://github.com/sqlstack-io/sqlquack/commit/0b68995104fc730dead340578810c52fc3bdfe8c))
* **sqlserver:** read FOR XML, FOR JSON and FOR BROWSE, and lay out FOR XML and FOR JSON as SQLClean does ([aa6da9b](https://github.com/sqlstack-io/sqlquack/commit/aa6da9ba9e07326bb474bc66cda743cf16c72796))
* **sqlserver:** read join hints, REMOTE only after INNER, and keep them in the join keyword when laying out ([fd8b0eb](https://github.com/sqlstack-io/sqlquack/commit/fd8b0eb118922ae1b759e36c7e2ce45db9d13765))
* **sqlserver:** read table hints, with SQL Server's conflict rules and the hints a write target refuses ([c24aa5d](https://github.com/sqlstack-io/sqlquack/commit/c24aa5d2be03c3f0a071492ac6db47fb7a65bf6e))
* **sqlserver:** read table variables as table sources and write targets, without the hints and samples SQL Server refuses them ([2c93771](https://github.com/sqlstack-io/sqlquack/commit/2c93771ea64d81daab371da242090cd26e16c31f))
* **sqlserver:** read TABLESAMPLE on a table name, after its alias and before its hints, as SQL Server does ([c6bbd9c](https://github.com/sqlstack-io/sqlquack/commit/c6bbd9cfa0d4ddcbe6c9ea58e7a86ecda75620ef))


### Bug Fixes

* **census:** keep model chaining opt-in ([8c25d57](https://github.com/sqlstack-io/sqlquack/commit/8c25d57dd9da846f3f335dfcf8fa73bfb14961d5))
* **cli:** mark differences the defaults allow only in part ([eab0a1d](https://github.com/sqlstack-io/sqlquack/commit/eab0a1d3bbbd5ef208e000a07c58c5f485490ced))
* **cli:** say known difference in census, review and verify output ([df82e77](https://github.com/sqlstack-io/sqlquack/commit/df82e77f2c3ed0f1bb62aaf7746c4c01a1f2ee2b))
* **convert:** name the project's sqlquack.toml by its name, not its folder's path ([affd49f](https://github.com/sqlstack-io/sqlquack/commit/affd49fe29b59442edbc6d059e466075079d7c40))
* **coverage:** refuse cited translation cases whose path has an empty, . or .. part ([4dfb5fc](https://github.com/sqlstack-io/sqlquack/commit/4dfb5fc972f1eca7c2628b602ed36cb00d664c6a))
* **diagnostics:** say what must be true of the session, not how to change the setting ([64166cc](https://github.com/sqlstack-io/sqlquack/commit/64166cc438cc549c54ef07f14be5f635dc74713c))
* **diagnostics:** show a known difference's fine and wrong cases as whole sentences ([e87b620](https://github.com/sqlstack-io/sqlquack/commit/e87b620ccfecb5074eac58b0566751a0a1b03100))
* **distributions:** compile DuckDB's ICU extension into every bundled build ([5b4ee0f](https://github.com/sqlstack-io/sqlquack/commit/5b4ee0fa3305011bf52de152627fccaa5bd2b3ab))
* **distributions:** compile DuckDB's json extension into every bundled build ([267e0b9](https://github.com/sqlstack-io/sqlquack/commit/267e0b97036d81da35698c27844d4cf11a125751))
* **distributions:** keep DuckDB's compiled-in extensions in Linux links ([f1cbdb6](https://github.com/sqlstack-io/sqlquack/commit/f1cbdb6e7a236c8cd18581606b6fcaacd9bd57a2))
* **distributions:** name DuckDB's release version in builds from its sources ([cae4c1c](https://github.com/sqlstack-io/sqlquack/commit/cae4c1cb49087d8a8b149e790f5dd9513b22f3da))


### Performance Improvements

* cast a widened number literal to its wider DECIMAL only once ([cfaa28d](https://github.com/sqlstack-io/sqlquack/commit/cfaa28d7bd6c4a0dfe83896998b8eccf89bde3af))
* **semantics:** analyse a statement's lineage and findings in one pass ([4da19b0](https://github.com/sqlstack-io/sqlquack/commit/4da19b07639dd58eb249786ad469ca24e8e03fc5))
* **semantics:** cheaper per-level findings bookkeeping ([5349692](https://github.com/sqlstack-io/sqlquack/commit/5349692072ef9e43861f2b8c761132cbcfe418a2))
* **semantics:** read a level's output aliases without copying them per projection ([6be2847](https://github.com/sqlstack-io/sqlquack/commit/6be2847cb7d0e3babcfcfac19906545823808fac))
* **semantics:** read each Snowflake type spelling once per thread ([7013ca5](https://github.com/sqlstack-io/sqlquack/commit/7013ca5d8154eecc26d84f1fd953746b8f34c9cd))
* **semantics:** reuse a level's FROM items between resolution and findings ([31c42e8](https://github.com/sqlstack-io/sqlquack/commit/31c42e80954e99aa2088461a2fe61daffbb399c7))
* **semantics:** share a level's alias-free traces between resolution and findings ([87786d3](https://github.com/sqlstack-io/sqlquack/commit/87786d3340acdeb52224ecb92d19e7faa9018db1))
* **semantics:** share a resolved query's column list instead of copying it ([6e0f593](https://github.com/sqlstack-io/sqlquack/commit/6e0f593194df8a938a879fb7a59f52048c9eaf09))
* **syntax:** box the star expression so every expression moves fewer bytes ([c786e78](https://github.com/sqlstack-io/sqlquack/commit/c786e78d8ddfac730bd20c7645a0f13579ab31d8))
* **syntax:** check strict coverage on the parser's own tokens ([73a6fff](https://github.com/sqlstack-io/sqlquack/commit/73a6fffe8dc9821c0c5b80fc7f28e32688f42608))
* **syntax:** let dialect parsers inline token text reads ([fe9a0ee](https://github.com/sqlstack-io/sqlquack/commit/fe9a0eeade936bd34229aa40d0125277ad15f72c))
* **syntax:** list children without tracking their paths ([6c054a0](https://github.com/sqlstack-io/sqlquack/commit/6c054a0be3a62fea24de1d8772e8ee77a16169fe))
* **syntax:** look Snowflake reserved words up instead of scanning the list ([503ecee](https://github.com/sqlstack-io/sqlquack/commit/503ecee7e056316c9b1c84129b4c387a162f0bb2))
* **syntax:** read ASCII single-character tokens and identifier quotes from a table ([754664d](https://github.com/sqlstack-io/sqlquack/commit/754664d594e273c75991a48900082eaed52523d7))
* **syntax:** reserve the token list once per tokenize run ([2096c69](https://github.com/sqlstack-io/sqlquack/commit/2096c698a967af5f10659224c09d8eb5a101b907))
