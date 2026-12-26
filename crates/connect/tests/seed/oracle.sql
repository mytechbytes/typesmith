-- For the user that reads, in a pluggable database such as FREEPDB1.
create table invoices (no varchar2(20), customer_id number, total number(12, 2), issued date, note varchar2(100));
insert into invoices values ('A-1', 7, 90501.00, date '2026-12-26', null);
create table items (customer_id number, name varchar2(20), amount number(12, 2));
insert into items values (7, 'Paper', 500.50);
insert into items values (7, 'Ink', 90000.50);
insert into items values (7, 'Free', 0);
insert into items values (8, 'Other', 9);
commit;
exit
