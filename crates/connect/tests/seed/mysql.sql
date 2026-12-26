-- For the database `billing`.
create table invoices (no varchar(20), customer_id int, total decimal(12, 2), issued date, note text);
insert into invoices values ('A-1', 7, 90501.00, '2026-12-26', null);
create table items (customer_id int, name varchar(20), amount decimal(12, 2));
insert into items values (7, 'Paper', 500.50), (7, 'Ink', 90000.50), (7, 'Free', 0), (8, 'Other', 9);
