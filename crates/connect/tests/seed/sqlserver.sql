create database billing;
go
use billing;
create table invoices (no nvarchar(20), customer_id int, total decimal(12, 2), issued date, note nvarchar(max));
insert into invoices values (N'A-1', 7, 90501.00, '2026-12-26', null);
create table items (customer_id int, name nvarchar(20), amount decimal(12, 2));
insert into items values (7, N'Paper', 500.50), (7, N'Ink', 90000.50), (7, N'Free', 0), (8, N'Other', 9);
go
