-- SQL Server Developer 16.0.4335.5, sqlcmd 18.7 with quoted identifiers on.
-- Disposable instance only. Run bare cases after creating blank_probe and its user.
-- Run seeded cases before the retry section. For converts, apply setup_sql per case.
-- Each execution uses the recorded database, a new connection and the batch sequence:
-- SET NOCOUNT ON; SET LOCK_TIMEOUT 3000; EXECUTE AS USER='query_probe'; BEGIN TRANSACTION;
-- GO
-- <statement>
-- GO
-- ROLLBACK;
-- GO
-- A failed batch closes the connection and rolls back. Sequence increments persist.
-- output_lines counts sqlcmd text lines, not result rows. No row equality is asserted.
-- main and draft report strict parser verdicts at d2a2f44c and the administration stack, respectively.

CREATE DATABASE [blank_probe];
GO
USE [blank_probe];
GO
CREATE USER query_probe WITHOUT LOGIN WITH DEFAULT_SCHEMA=dbo; ALTER ROLE db_datareader ADD MEMBER query_probe; ALTER ROLE db_datawriter ADD MEMBER query_probe; GRANT REFERENCES TO query_probe; GRANT VIEW DEFINITION TO query_probe;
GO
CREATE DATABASE [db];
GO
USE [db];
GO
CREATE USER query_probe WITHOUT LOGIN WITH DEFAULT_SCHEMA=dbo; ALTER ROLE db_datareader ADD MEMBER query_probe; ALTER ROLE db_datawriter ADD MEMBER query_probe; GRANT REFERENCES TO query_probe; GRANT VIEW DEFINITION TO query_probe;
GO
CREATE TABLE a(id int); INSERT a VALUES (2);
CREATE TABLE b(id int); INSERT b VALUES (2);
CREATE TABLE archive_items(id int);CREATE TABLE [log]([key] int);CREATE TABLE changes(id int,k int,v int DEFAULT 4,title nvarchar(50),doc xml,path_id hierarchyid,item_path hierarchyid,parent_path hierarchyid);
CREATE TABLE items(id int,k int,v int DEFAULT 4,title nvarchar(50),doc xml,path_id hierarchyid,item_path hierarchyid,parent_path hierarchyid);CREATE TABLE parts(id int,k int,v int DEFAULT 4,title nvarchar(50),doc xml,path_id hierarchyid,item_path hierarchyid,parent_path hierarchyid);
INSERT items VALUES (2,4,4,N'blue','<items><item id="3">green</item></items>','/1/','/2/','/');
INSERT parts VALUES (2,4,4,N'blue','<catalog><item id="3">green</item></catalog>','/1/','/2/','/');
CREATE TABLE history_items(id int PRIMARY KEY,s datetime2 GENERATED ALWAYS AS ROW START NOT NULL,e datetime2 GENERATED ALWAYS AS ROW END NOT NULL,PERIOD FOR SYSTEM_TIME(s,e)) WITH (SYSTEM_VERSIONING=ON);INSERT history_items(id) VALUES(2);
CREATE SEQUENCE seq AS int START WITH 1;CREATE SEQUENCE counter AS int START WITH 1;
GRANT UPDATE ON OBJECT::dbo.seq TO query_probe;GRANT UPDATE ON OBJECT::dbo.counter TO query_probe;
CREATE PARTITION FUNCTION by_id(int) AS RANGE RIGHT FOR VALUES (3);CREATE PARTITION FUNCTION bucket(int) AS RANGE RIGHT FOR VALUES (5);
GO
CREATE SCHEMA [data];
GO
CREATE SCHEMA [s];
GO
CREATE XML SCHEMA COLLECTION dbo.[Items] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::dbo.[Items] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION [data].[Item List] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::[data].[Item List] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION [s].[c] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::[s].[c] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION dbo.[a.b] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::dbo.[a.b] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION [s].[select] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::[s].[select] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION dbo.[content] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::dbo.[content] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION dbo.[document] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::dbo.[document] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION dbo.[a]]b] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::dbo.[a]]b] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION dbo.[c] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::dbo.[c] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION dbo.[catalog] AS N'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::dbo.[catalog] TO query_probe;
GO
CREATE XML SCHEMA COLLECTION dbo.[parts] AS N'<xs:schema targetNamespace="urn:parts" xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema><xs:schema targetNamespace="urn:orders" xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a" type="xs:string"/></xs:schema>';
GRANT EXECUTE ON XML SCHEMA COLLECTION::dbo.[parts] TO query_probe;
GO
CREATE DATABASE [graph_probe];
GO
USE [graph_probe];
GO
CREATE USER query_probe WITHOUT LOGIN WITH DEFAULT_SCHEMA=dbo; ALTER ROLE db_datareader ADD MEMBER query_probe; ALTER ROLE db_datawriter ADD MEMBER query_probe; GRANT REFERENCES TO query_probe; GRANT VIEW DEFINITION TO query_probe;
GO
CREATE TABLE a(id int) AS NODE; INSERT a(id) VALUES(2);
CREATE TABLE b(id int) AS NODE; INSERT b(id) VALUES(2);
CREATE TABLE nodes(id int) AS NODE; INSERT nodes(id) VALUES(2);
CREATE TABLE items(id int) AS NODE; INSERT items(id) VALUES(2);
CREATE TABLE parts(id int) AS NODE; INSERT parts(id) VALUES(2);
CREATE TABLE edges(v int) AS EDGE;CREATE TABLE links(v int,[key] int) AS EDGE;
INSERT edges($from_id,$to_id,v) SELECT a.$node_id,b.$node_id,3 FROM nodes a,nodes b;
GO
CREATE DATABASE [pivot_probe];
GO
USE [pivot_probe];
GO
CREATE USER query_probe WITHOUT LOGIN WITH DEFAULT_SCHEMA=dbo; ALTER ROLE db_datareader ADD MEMBER query_probe; ALTER ROLE db_datawriter ADD MEMBER query_probe; GRANT REFERENCES TO query_probe; GRANT VIEW DEFINITION TO query_probe;
GO
CREATE TABLE items(k varchar(8),v int);INSERT items VALUES('x',4);
GO
CREATE DATABASE [unpivot_probe];
GO
USE [unpivot_probe];
GO
CREATE USER query_probe WITHOUT LOGIN WITH DEFAULT_SCHEMA=dbo; ALTER ROLE db_datareader ADD MEMBER query_probe; ALTER ROLE db_datawriter ADD MEMBER query_probe; GRANT REFERENCES TO query_probe; GRANT VIEW DEFINITION TO query_probe;
GO
CREATE TABLE items(a int,b int);INSERT items VALUES(3,4);
GO
CREATE DATABASE [string_probe];
GO
USE [string_probe];
GO
CREATE USER query_probe WITHOUT LOGIN WITH DEFAULT_SCHEMA=dbo; ALTER ROLE db_datareader ADD MEMBER query_probe; ALTER ROLE db_datawriter ADD MEMBER query_probe; GRANT REFERENCES TO query_probe; GRANT VIEW DEFINITION TO query_probe;
GO
CREATE TABLE items(id int,v nvarchar(40)); INSERT items VALUES (2,'a');
GO
CREATE DATABASE [text_probe];
GO
USE [text_probe];
GO
CREATE USER query_probe WITHOUT LOGIN WITH DEFAULT_SCHEMA=dbo; ALTER ROLE db_datareader ADD MEMBER query_probe; ALTER ROLE db_datawriter ADD MEMBER query_probe; GRANT REFERENCES TO query_probe; GRANT VIEW DEFINITION TO query_probe;
GO
CREATE TABLE items(id int,body text); INSERT items VALUES(2,'example'); CREATE TABLE parts(id int,raw text); INSERT parts VALUES(2,'example');
GO
-- Retry section
USE db;
ALTER TABLE a ADD v int;
CREATE INDEX ix ON items(id);
ALTER TABLE items ADD created_at datetime,payload varbinary(max),node_value nvarchar(1000),edge_value nvarchar(1000),old_path hierarchyid,new_path hierarchyid;
ALTER TABLE parts ADD old_path hierarchyid,new_path hierarchyid;
GO
UPDATE a SET v=3;
UPDATE items SET v=1,created_at='20240203',payload=COMPRESS('abc'),node_value=NODE_ID_FROM_PARTS(1,3),edge_value=EDGE_ID_FROM_PARTS(3,2),old_path='/',new_path='/1/',title='12';
UPDATE parts SET old_path='/',new_path='/1/';
GO
USE string_probe;ALTER TABLE items ADD title varchar(64);
GO
UPDATE items SET v='b',title='{"items":[1],"id":1}';
GO
