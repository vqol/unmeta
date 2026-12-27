.class public LT;
.super Ljava/lang/Object;
.field static key:Ljava/lang/String;
.method public static show(Ljava/lang/String;)Ljava/lang/String;
    .locals 1
    sget-object v0, LT;->key:Ljava/lang/String;
    if-nez v0, :there
    sput-object p0, LT;->key:Ljava/lang/String;
    :there
    sget-object v0, LT;->key:Ljava/lang/String;
    invoke-virtual {v0, p0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
.method public static test()V
    .locals 1
    const-string v0, "ab"
    invoke-static {v0}, LT;->show(Ljava/lang/String;)Ljava/lang/String;
    return-void
.end method
